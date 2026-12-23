//! CreateObject: a creature or an
//! item made from a template at a location, taking the module's next object id as the game's
//! constructor does, so the ids scripts make line up with the recordings'.
//!
//! Modelled: creatures (UTC, NW_BADGER when there is none; a failed load deletes the
//! creature and its id is gone) with the appear animation's effect (type 0x51), items (UTI) and
//! placeables (UTP). Not modelled: waypoints and stores (the answer is "not modelled"; the engine
//! makes a waypoint and pushes OBJECT_INVALID, a store from its UTM added to the area), a
//! template's variable table.

use tsl_items::spawn_bag::{BagMarks, BagTable, BagTables, BagWorld, LoadedBag};
use tsl_nwscript::builtins;
use tsl_nwscript::commands::{INVALID, kind as object_kind};
use tsl_nwscript::scriptlog::Spawn;
use tsl_nwscript::vm::Value;
use tsl_world::rules::Table;
use tsl_world::{Item, NoTalk, ObjectId};

use crate::area::Thing;
use crate::script::{Answer, ENGINE_LOCATION, Engine, Runner};
use crate::transition;

/// NWScript's OBJECT_TYPE_* the routine switches on.
pub const OBJECT_TYPE_CREATURE: i32 = 1;
pub const OBJECT_TYPE_ITEM: i32 = 2;
pub const OBJECT_TYPE_WAYPOINT: i32 = 0x20;
pub const OBJECT_TYPE_PLACEABLE: i32 = 0x40;
pub const OBJECT_TYPE_STORE: i32 = 0x80;

/// The routine of this module: CreateObject(type, template, location, use appear animation =
/// FALSE). None for any other.
pub(crate) fn answer(runner: &mut Runner, name: &str, caller: u32, a: &[Value]) -> Option<Answer> {
    (name == "CreateObject").then(|| create_object(runner, caller, a))
}

/// : `caller` is the script's object (the VM's +8), the appear effect's creator.
fn create_object(runner: &mut Runner, caller: u32, a: &[Value]) -> Answer {
    const BAD: Answer = Answer::NotModelled("arguments of unexpected types");
    let (Some(Value::Int(kind)), Some(Value::String(template))) = (a.first(), a.get(1)) else { return BAD };
    let Some((position, orientation)) = runner.location(a, 2) else { return BAD };
    let appear = match a.get(3) {
        Some(Value::Int(v)) => *v,
        None => 0,
        _ => return BAD,
    };
    let mut name = [0u8; 16];
    for (slot, c) in name.iter_mut().zip(template.chars()) {
        *slot = (c as u32 as u8).to_ascii_lowercase();
    }
    // No module or area: nothing is made and the answer is OBJECT_INVALID.
    if runner.server.area.is_none() {
        return Answer::Push(vec![Value::Object(INVALID)]);
    }
    // A party of one has no leader change in the simulation (k_hen_leadchng doesn't run for
    // it), so its client's party was never put together; the game's holds the player by now,
    // and a new creature's party check hears and sees it first (the recorded commandos of
    // 851NIH: their first two events are the player's heard and seen).
    if runner.server.party.client_slots.is_empty() && runner.server.party.creatures.len() == 1 {
        crate::load::assemble_client_party(runner);
    }
    let id = match *kind {
        OBJECT_TYPE_CREATURE => create_creature(runner, &name, position, orientation, (appear != 0).then_some(caller)),
        OBJECT_TYPE_ITEM => create_item(runner, &name, position, orientation),
        OBJECT_TYPE_WAYPOINT => create_waypoint(runner, &name, position, orientation),
        OBJECT_TYPE_PLACEABLE => create_placeable(runner, &name, position, orientation),
        OBJECT_TYPE_STORE => return Answer::NotModelled("CreateObject of a store"),
        // Any other type makes nothing.
        _ => INVALID,
    };
    Answer::Push(vec![Value::Object(id)])
}

/// The most ids the game may have used between two recorded spawns that the recording never
/// names (a dead fighter's body bag, SpawnBodyBag: the replay's fighters don't always die and
/// get destroyed when the game's did, so the simulation's counter trails by one or two a wave).
const MAX_UNNAMED_IDS: u32 = 2;

/// A spawn's recorded id says where the game's counter stood: when the simulation's is a few
/// behind, the ids between are the game's own objects the replay doesn't make (counted as
/// used, so the spawn takes the game's id and the objects after it keep theirs).
fn skip_unnamed_ids(runner: &mut Runner, game_id: u32) {
    let next = &mut runner.server.ids.next_object[0];
    if game_id != INVALID && game_id > *next && game_id - *next <= MAX_UNNAMED_IDS {
        *next = game_id;
    }
}

/// A creature the runtime spawned itself (a recording's `S` line, the dev room arena): what its
/// calls did, in the simulation - Location(position, facing) as host.rs makes it, CreateObject
/// (OBJECT_TYPE_CREATURE, template, location) as a script's, then ChangeToStandardFaction's
/// creature case (CSWSFaction::AddMember: the creature's faction). The id the simulation made
/// (OBJECT_INVALID for a failed load), or None if CreateObject wasn't modelled.
pub fn spawn(runner: &mut Runner, spawn: &Spawn) -> Option<u32> {
    skip_unnamed_ids(runner, spawn.id);
    let r = spawn.facing as f64 * builtins::DEGREES_TO_RADIANS;
    let orientation = builtins::normalize([r.cos() as f32, r.sin() as f32, 0.0]);
    let h = runner.new_engine(Engine::Location { position: spawn.position, orientation });
    let args = [Value::Int(OBJECT_TYPE_CREATURE), Value::String(spawn.template.clone()), Value::Engine(ENGINE_LOCATION, h), Value::Int(0)];
    let Answer::Push(pushed) = create_object(runner, INVALID, &args) else { return None };
    let Some(&Value::Object(id)) = pushed.first() else { return None };
    if let (Some(faction), Some(area)) = (spawn.faction, runner.server.area.as_mut())
        && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id))
    {
        c.data.stats.faction = faction;
    }
    Some(id)
}

/// Spawns a custom CharGen character (`.bic` GFF bytes) into the active area as an extra party
/// member for a co-op guest when no companion is available yet.
///
/// Allocates a normal creature object id, clears `is_pc` and `player_created` so single-player
/// scripts and saves never mistake it for the host Exile, keeps `party_member = 1` and the PC
/// faction so combat, visibility, and knockout rules treat it as an ally, clears NPC scripts, and
/// places it on a safe walkmesh point near `position`.
pub fn spawn_bic_creature(runner: &mut Runner, bic: &[u8], position: [f32; 3], facing_rad: f32, tag: &[u8]) -> Result<u32, String> {
    use tsl_world::gff::Reader;
    let f = tsl_world::gff::File::new(bic).ok_or_else(|| "the guest character file isn't a valid GFF (.bic)".to_string())?;
    let top = f.top_level().unwrap_or(0);
    runner.server.rules.pc_level = crate::creature_stats::rules_server(runner).pc_level;
    runner.server.sync_effect_counter();
    let s = &mut runner.server;
    let talk = s.talk_table();
    let talk_ref: &dyn tsl_world::loc::Talk = match &talk {
        Some(t) => &**t,
        None => &NoTalk,
    };
    let (mut c, _constructed) = tsl_world::git::load_player_character(&f, top, &mut s.ids, &s.resman, talk_ref, &s.rules)
        .ok_or_else(|| "the guest character file's stats didn't load".to_string())?;
    s.sync_effect_counter();
    // Use a normal non-PC object id like spawned companions so PC id slots stay clean.
    let id = s.ids.allocate(false);
    c.object.id = id;
    c.stats.is_pc = 0;
    c.player_created = 0;
    c.party_member = 1;
    c.commandable = 1;
    c.scripts = Default::default();
    if !tag.is_empty() {
        c.object.tag = tag.to_vec();
    }
    if c.object.current_hp == 0 && c.object.max_hp > 0 {
        c.object.current_hp = c.object.max_hp;
    }
    // Fresh CharGen .bic files have no body slot item equipped (the prologue/Peragus scripts dress
    // the Exile later); equip standard starter clothing so the guest doesn't spawn in underwear.
    if !c.equipment.iter().any(|(slot, _)| *slot == 0x02) {
        let mut tpl = [0u8; 16];
        let name = b"g_a_clothes01";
        tpl[..name.len()].copy_from_slice(name);
        let item_id = s.ids.allocate(false);
        let mut clothes = Item::new(item_id);
        let (loaded, _) = tsl_world::git::load_item_template(&mut clothes, &tpl, &mut s.ids, &s.resman, talk_ref, &s.rules);
        if loaded {
            c.equipment.push((0x02, clothes));
        }
    }
    let orientation = [facing_rad.cos(), facing_rad.sin(), 0.0];
    c.object.set_orientation(orientation.map(f32::to_bits));
    let mut at = position;
    if let Some(area) = s.area.as_ref() {
        let walker = crate::place::walker(&c, &s.rules);
        if let Ok(Some(safe)) = area.compute_safe_location(position, transition::PLAYER_SEARCH, &walker, true) {
            at = safe;
        }
        if let Ok((z, _)) = tsl_walkmesh::compute_height(&area.walkmesh, at, true, None) {
            at[2] = z;
        }
        c.object.set_position(at.map(f32::to_bits), false);
    }
    let id_raw = id.0;
    let name = String::from_utf8_lossy(&c.object.tag).into_owned();
    runner.create_note(format!("create: co-op guest BIC creature {id_raw:#x} \"{name}\" at {at:?}"));
    for why in crate::creature_ops::place_new(runner, c, at, 1, 1) {
        runner.server.warnings.push(format!("co-op BIC {id_raw:#x}'s AddToArea: {why}"));
    }
    let st = runner.server.state_mut(id_raw);
    st.spawned = true;
    st.commandable = true;
    Ok(id_raw)
}

fn create_creature(runner: &mut Runner, name: &[u8; 16], position: [f32; 3], orientation: [f32; 3], appear: Option<u32>) -> u32 {
    // The loaders' rules read G_PC_LEVEL (a scaled creature's level: its current hit and Force
    // points are worked out from it).
    runner.server.rules.pc_level = crate::creature_stats::rules_server(runner).pc_level;
    runner.server.sync_effect_counter();
    let s = &mut runner.server;
    let talk = s.talk_table();
    let talk_ref: &dyn tsl_world::loc::Talk = match &talk {
        Some(t) => &**t,
        None => &NoTalk,
    };
    let (made, _constructed) = tsl_world::git::create_creature(name, &mut s.ids, &s.resman, talk_ref, &s.rules);
    s.sync_effect_counter();
    let Some(mut c) = made else { return INVALID };
    let id = c.object.id.0;
    s.spawned_templates.insert(id, *name);
    c.object.set_orientation(orientation.map(f32::to_bits));
    let mut line = String::new();
    if let Some(area) = s.area.as_ref() {
        let walker = crate::place::walker(&c, &s.rules);
        let mut at = position;
        let safe = area.compute_safe_location(position, transition::PLAYER_SEARCH, &walker, true);
        if let Ok(Some(safe)) = safe {
            at = safe;
        }
        let height = tsl_walkmesh::compute_height(&area.walkmesh, at, true, None);
        if let Ok((z, _)) = height {
            at[2] = z;
        }
        line = format!("asked at {position:?}, ComputeSafeLocation {safe:?}, ComputeHeight {height:?}, placed at {at:?}");
        c.object.set_position(at.map(f32::to_bits), false);
    }
    let at = c.object.position();
    let tag = String::from_utf8_lossy(&c.object.tag).into_owned();
    runner.create_note(format!("create: CreateObject creature {id:#x} \"{tag}\" ({}): {line}", String::from_utf8_lossy(name).trim_end_matches('\0')));
    let before = |runner: &mut Runner, id: u32| {
        if let Some(creator) = appear {
            apply_appear(runner, id, creator);
        }
    };
    for why in crate::creature_ops::place_new_with(runner, c, at, 1, 1, before) {
        runner.server.warnings.push(format!("CreateObject {id:#x}'s AddToArea: {why}"));
    }
    id
}

/// The appear effect's type.
pub const APPEAR_EFFECT: u16 = 0x51;

/// CreateObject's appear effect: `new CGameEffect(1)` (an id from the
/// effect counter), type 0x51, SetCreator(the script's object), then CSWSObject::ApplyEffect
/// (effect, 0, 0) on the creature, through tsl-rules.
fn apply_appear(runner: &mut Runner, id: u32, creator: u32) {
    let mut e = tsl_rules::game_effect::GameEffect::constructed(1, &mut runner.server.effect_counter);
    e.kind = APPEAR_EFFECT;
    e.creator = creator;
    let effect = e.id;
    let applied = crate::combat::with_view(runner, &mut crate::script::Quiet, |v| {
        let handle = v.add_loose(e);
        tsl_rules::effect_list::apply_effect(v, ObjectId(id), handle, 0, 0)
    });
    let actions: Vec<u32> = runner.server.state(id).map(|s| s.actions.nodes.iter().map(|n| n.kind).collect()).unwrap_or_default();
    runner.create_note(format!("create: CreateObject's appear effect {effect} (type 0x51 by {creator:#x}) on {id:#x}: {applied:?}; its actions now {actions:x?}"));
}

/// The placeable case: `new CSWSPlaceable(OBJECT_INVALID)` takes the next
/// id and is never static; LoadFromTemplate(resref, 0) (its answer not tested: the placeable is
/// kept without a template too); SetPosition(the location, 1, 1, 0): the location's point as
/// given, no height looked up; CSWSObject::SetOrientation(the location's facing); then
/// CSWSPlaceable::SetOrientation(the rotation about +z by Yaw(facing) times pi/180, a float)
/// AddToArea(area, &the location's point, 1) (`SimArea::place_placeable`, as the GIT's
/// placeables). The constructor's AddObject(0) puts it in the AI master's list at level 0, as a
/// GIT placeable's; LoadPlaceable adds its tag to the module's table.
fn create_placeable(runner: &mut Runner, name: &[u8; 16], position: [f32; 3], orientation: [f32; 3]) -> u32 {
    runner.server.sync_effect_counter();
    let s = &mut runner.server;
    let talk = s.talk_table();
    let talk_ref: &dyn tsl_world::loc::Talk = match &talk {
        Some(t) => &**t,
        None => &NoTalk,
    };
    let (mut p, there, constructed) = tsl_world::git::create_placeable(name, &mut s.ids, &s.resman, talk_ref, &s.rules);
    s.sync_effect_counter();
    let id = p.object.id.0;
    p.object.set_position(position.map(f32::to_bits), false);
    p.object.set_orientation(orientation.map(f32::to_bits));
    let angle = (tsl_world::object::yaw(p.object.orientation()) as f64 * crate::place::DEGREES) as f32;
    p.set_orientation(tsl_world::object::quaternion([0.0, 0.0, 1.0], angle));
    s.ai.add(id, 0);
    s.made.push((object_kind::PLACEABLE, id));
    for c in constructed.iter().filter(|c| c.kept) {
        if c.id.0 == id {
            s.module.tags.add(&p.object.tag, id);
        }
    }
    let tag = String::from_utf8_lossy(&p.object.tag).into_owned();
    let line = format!(
        "create: CreateObject placeable {id:#x} \"{tag}\" ({}): template {}, at {position:?} facing {orientation:?} (yaw {angle} rad), appearance {}, static {}",
        String::from_utf8_lossy(name).trim_end_matches('\0'),
        if there { "loaded" } else { "not there (kept, as the handler keeps it)" },
        p.appearance,
        p.is_static
    );
    if let Some(area) = s.area.as_mut() {
        let files = |n: &str, t: tsl_formats::ResType| s.resman.read(n, t).ok().flatten();
        area.place_placeable(p, &s.rules, &files);
    }
    runner.create_note(line);
    id
}

/// The item case: the constructor's id, LoadFromTemplate (its result isn't checked), the
/// position and orientation, AddToArea.
fn create_item(runner: &mut Runner, name: &[u8; 16], position: [f32; 3], orientation: [f32; 3]) -> u32 {
    let s = &mut runner.server;
    let talk = s.talk_table();
    let talk_ref: &dyn tsl_world::loc::Talk = match &talk {
        Some(t) => &**t,
        None => &NoTalk,
    };
    let id = s.ids.allocate(false);
    let mut item = Item::new(id);
    let (loaded, made) = tsl_world::git::load_item_template(&mut item, name, &mut s.ids, &s.resman, talk_ref, &s.rules);
    if loaded {
        s.module.tags.add(&item.object.tag, id.0);
        let mut tags = Vec::new();
        crate::items::collect_tags(&item.contents, &mut tags);
        for (inner, tag) in tags {
            if made.iter().any(|c| c.kept && c.id.0 == inner) {
                s.module.tags.add(&tag, inner);
            }
        }
    }
    item.object.set_position(position.map(f32::to_bits), false);
    item.object.set_orientation(orientation.map(f32::to_bits));
    s.made.push((object_kind::ITEM, id.0));
    if let Some(area) = s.area.as_mut() {
        item.object.area = area.header.id;
        area.objects.insert(id, Thing::Item(Box::new(item)));
        area.add_to_list(ObjectId(id.0));
    }
    id.0
}

/// The waypoint case (e.g. `k_align_movie.ncs` calling `CreateObject(OBJECT_TYPE_WAYPOINT,
/// "g_lastlocal", GetLocation(GetFirstPC()), 0)` before jumping to `853NIH` so the return
/// transition `StartNewModule(prev, "K_LAST_LOCATION")` places the player back where they stood
/// instead of falling back to module entry).
fn create_waypoint(runner: &mut Runner, name: &[u8; 16], position: [f32; 3], orientation: [f32; 3]) -> u32 {
    let s = &mut runner.server;
    let talk = s.talk_table();
    let talk_ref: &dyn tsl_world::loc::Talk = match &talk {
        Some(t) => &**t,
        None => &NoTalk,
    };
    let res_name = String::from_utf8_lossy(name).trim_end_matches('\0').to_ascii_lowercase();
    let id = s.ids.allocate(false);
    let mut wp = tsl_world::Waypoint::new(id);
    if let Ok(Some(bytes)) = s.resman.read(&res_name, tsl_formats::ResType(2058))
        && let Some(file) = tsl_world::gff::File::new(&bytes)
    {
        wp.load(&file, 0, talk_ref);
    } else if wp.object.tag.is_empty() {
        wp.object.tag = res_name.as_bytes().to_vec();
    }
    let mut at = position;
    if let Some(area) = s.area.as_ref()
        && let Ok((z, _)) = tsl_walkmesh::compute_height(&area.walkmesh, at, true, None)
    {
        at[2] = z;
    }
    wp.object.set_position(at.map(f32::to_bits), false);
    wp.object.set_orientation(orientation.map(f32::to_bits));
    // Replace any stale `K_LAST_LOCATION` waypoint in the area so repeated vision/cutscene
    // returns always land at the most recent location.
    if wp.object.tag.eq_ignore_ascii_case(b"k_last_location")
        && let Some(area) = s.area.as_mut()
    {
        let stale: Vec<ObjectId> = area
            .objects
            .iter()
            .filter_map(|(&oid, thing)| match thing {
                Thing::Waypoint(existing) if existing.object.tag.eq_ignore_ascii_case(b"k_last_location") => Some(oid),
                _ => None,
            })
            .collect();
        for oid in stale {
            area.objects.remove(&oid);
            area.list.retain(|&o| o != oid);
            s.module.tags.remove(oid.0);
        }
    }
    let tag = String::from_utf8_lossy(&wp.object.tag).into_owned();
    s.module.tags.add(&wp.object.tag, id.0);
    s.made.push((object_kind::WAYPOINT, id.0));
    if let Some(area) = s.area.as_mut() {
        wp.object.area = area.header.id;
        area.objects.insert(id, Thing::Waypoint(Box::new(wp)));
        area.add_to_list(id);
    }
    runner.create_note(format!("create: CreateObject waypoint {:#x} \"{tag}\" ({res_name}) at {at:?}", id.0));
    id.0
}

pub fn body_bag(runner: &mut Runner, id: u32) -> Option<u32> {
    let s = &mut runner.server;
    if s.area.as_ref().is_some_and(|a| a.creature(ObjectId(id)).is_some()) {
        s.state_mut(id).destroy_event = true;
    }
    let area = s.area.as_ref()?;
    match area.objects.get(&ObjectId(id)) {
        Some(Thing::Creature(c)) => {
            let c = &c.data;
            let hp = (c.object.current_hp as u16).wrapping_add(c.object.bonus_hp as u16) as i16;
            if c.stats.is_pc != 0 || c.is_destroyable == 0 || c.party_member != 0 || hp > 0 {
                return None;
            }
            let mut world = crate::items::SimItems::new(runner);
            world.pin_creature(id);
            match tsl_items::spawn_bag::spawn_body_bag(&mut world, id) {
                Ok(bag) if bag != INVALID => Some(bag),
                _ => None,
            }
        }
        Some(Thing::Placeable(p)) => {
            if p.is_body_bag != 0 || p.has_inventory == 0 || p.inventory.is_empty() {
                return None;
            }
            let mut world = crate::items::SimItems::new(runner);
            match tsl_items::spawn_bag::spawn_body_bag(&mut world, id) {
                Ok(bag) if bag != INVALID => Some(bag),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The area's handler for AI event 17: the data's placeable (found
/// by GetGameObject, a placeable) is added to the area at the data's position - SetArea, the
/// position (the bag has had none until now), the area's object list. (A bag with a collision
/// mesh puts its box on the area's grid: not modelled.)
pub fn bag_arrives(runner: &mut Runner, area_id: u32, bag: u32, position: [u32; 3]) {
    let Some(area) = runner.server.area.as_mut() else { return };
    if area.header.id.0 != area_id {
        return;
    }
    let area_object = area.header.id;
    let Some(Thing::Placeable(p)) = area.objects.get_mut(&ObjectId(bag)) else { return };
    p.object.area = area_object;
    p.object.set_position(position, false);
    area.add_to_list(ObjectId(bag));
}

/// tsl-items' view of the tables a bag's appearance reads, over the simulation.
impl BagTables for crate::items::SimItems<'_> {
    fn int_entry(&self, table: BagTable, row: i32, column: &str) -> tsl_items::Answer<Option<i32>> {
        let table = match table {
            BagTable::Appearance => Table::Appearance,
            BagTable::Placeables => Table::Placeables,
            BagTable::BodyBag => Table::BodyBag,
        };
        // A table the simulation hasn't loaded has no cell (the game would read through null).
        Ok(tsl_world::rules::int_value(&self.runner.server.rules, table, row, column))
    }

    fn creature_body_bag(&self, creature: u32) -> u8 {
        self.runner.creature_of(creature).map_or(0, |c| c.data.body_bag)
    }

    fn creature_appearance_type(&self, creature: u32) -> u16 {
        self.runner.creature_of(creature).map_or(0, |c| c.data.stats.appearance_type)
    }

    fn placeable_body_bag(&self, placeable: u32) -> u8 {
        match self.runner.thing(placeable) {
            Some(Thing::Placeable(p)) => p.body_bag,
            _ => 0,
        }
    }

    fn placeable_appearance(&self, placeable: u32) -> u32 {
        match self.runner.thing(placeable) {
            Some(Thing::Placeable(p)) => p.appearance,
            _ => 0,
        }
    }
}

/// tsl-items' view of a spawned bag over the simulation.
impl BagWorld for crate::items::SimItems<'_> {
    fn position_of(&self, id: u32) -> [u32; 3] {
        self.runner.thing(id).map_or([0; 3], |t| t.object().position)
    }

    fn orientation_of(&self, id: u32) -> [f32; 3] {
        self.runner.thing(id).map_or([1.0, 0.0, 0.0], |t| t.object().orientation())
    }

    fn new_placeable(&mut self) -> tsl_items::Answer<u32> {
        let s = &mut self.runner.server;
        let area = s.area.as_mut().ok_or(tsl_items::Left)?;
        let id = s.ids.allocate(false);
        let mut bag = tsl_world::Placeable::new(id);
        // Made from OBJECT_INVALID (a new placeable): never static.
        bag.never_static = 1;
        area.objects.insert(id, Thing::Placeable(Box::new(bag)));
        s.made.push((object_kind::PLACEABLE, id.0));
        // The constructor's AddObject(0).
        s.ai.add(id.0, 0);
        Ok(id.0)
    }

    fn delete_placeable(&mut self, bag: u32) {
        let s = &mut self.runner.server;
        if let Some(area) = s.area.as_mut() {
            area.objects.remove(&ObjectId(bag));
        }
        s.ai.remove(bag);
        s.module.tags.remove(bag);
        s.state_mut(bag).destroyed = true;
    }

    fn load_bag(&mut self, bag: u32, l: &LoadedBag) {
        let s = &mut self.runner.server;
        let Some(Thing::Placeable(p)) = s.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(bag))) else { return };
        p.template = l.template;
        p.object.tag = l.tag.to_vec();
        p.loc_name = tsl_world::loc::Loc::new(l.name_strref);
        p.description = tsl_world::loc::Loc::new(l.description_strref);
        p.auto_remove_key = l.auto_remove_key;
        p.faction = l.faction;
        p.trap_disarmable = l.trap_disarmable;
        p.trap_detectable = l.trap_detectable;
        p.disarm_dc = l.disarm_dc;
        p.trap_detect_dc = l.trap_detect_dc;
        p.trap_flag = l.trap_flag;
        p.trap_one_shot = l.trap_one_shot;
        p.trap_type = l.trap_type;
        p.object.plot = l.plot;
        p.open_lock_dc = l.open_lock_dc;
        p.open_lock_diff = l.open_lock_diff;
        p.open_lock_diff_mod = l.open_lock_diff_mod;
        p.close_lock_dc = l.close_lock_dc;
        p.key_name = l.key_name.clone();
        p.appearance = l.appearance;
        p.object.max_hp = l.hit_points;
        p.object.set_current_hp(l.hit_points as i32);
        p.hardness = l.hardness;
        p.fort = l.fort;
        p.will = l.will;
        p.reflex = l.reflex;
        p.lockable = l.lockable;
        p.locked = l.locked;
        p.useable = l.useable;
        p.has_inventory = l.has_inventory;
        p.key_required = l.key_required;
        p.conversation = l.conversation;
        p.object.set_portrait(l.portrait);
        for script in p.scripts.iter_mut().take(l.scripts_cleared) {
            script.clear();
        }
        p.is_static = l.is_static;
        p.object.set_animation(l.animation);
        s.module.tags.add(l.tag, bag);
    }

    fn finish_bag(&mut self, bag: u32, m: &BagMarks) {
        let s = &mut self.runner.server;
        let Some(Thing::Placeable(p)) = s.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(bag))) else { return };
        p.is_body_bag = m.is_body_bag;
        if let Some(strref) = m.name_strref {
            p.loc_name = tsl_world::loc::Loc::new(strref);
        }
        p.is_corpse = m.is_corpse;
        p.die_when_empty = m.die_when_empty;
        if let Some(has) = m.has_inventory {
            p.has_inventory = has;
        }
        p.object.plot = m.plot;
        p.set_orientation(m.orientation);
        p.party_interact = m.party_interact;
    }

    fn post_bag_event(&mut self, caller: u32, area: u32, bag: u32, position: [u32; 3]) {
        let s = &mut self.runner.server;
        s.events.add_delta(&s.clock, 0, tsl_items::spawn_bag::EVENT_DELAY_MS, caller, area, crate::events::kind::SPAWN_BODY_BAG, crate::events::Data::BodyBag(bag, position));
    }
}
