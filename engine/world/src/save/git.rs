//! CSWSArea::SaveGIT: an area's.git in a saved game. A new GFF ("GIT "), the area's
//! variable tables, its weather and pending transition, then one list per kind of object
//! (SaveCreatures... SaveAreaEffects, tsl-module's standalone `save_list`: each object's ObjectId
//! its saver, and, but for creatures, whose saver does it itself, SaveObjectState), the area's
//! properties
//! (SaveProperties), the explored map (SaveMaps) and the placeable cameras
//! (SavePlaceableCameras).
//!
//! SaveGIT walks the area's object list and files each object
//! into its kind's list, so each list comes out in the area's order: the caller hands the objects
//! in it. Party members aren't saved here (the party table and
//! availnpcN.utc hold them), nor corpses (a placeable's IsCorpse).
//!
//! What the world doesn't model comes from `Source`, the GIT the area was loaded from as stored
//! (a saved game's, or the module's): the area's variables, its music and ambience
//! the explored
//! map, the placeable cameras, and each object's carried fields (by its ObjectId).

use std::collections::HashMap;

use crate::area::Area;
use crate::creature::Creature;
use crate::door::Door;
use crate::encounter::Encounter;
use crate::gff::{INT, Reader, Reads};
use crate::item::Item;
use crate::object::ObjectId;
use crate::placeable::Placeable;
use crate::rules::Rules;
use crate::sound::Sound;
use crate::store::Store;
use crate::trigger::Trigger;
use crate::waypoint::Waypoint;
use crate::aoe::AreaOfEffect;

use super::creature::object_state;
use super::gff::{F, Out};
use super::objects::Ctx;

/// The GIT an area was loaded from, as stored, with its lists' entries by ObjectId.
pub struct Source<'a> {
    pub top: &'a Out,
    entries: HashMap<(&'static str, u32), &'a Out>,
}

/// The lists SaveGIT writes, with their struct ids.
pub const LISTS: [(&str, u32); 10] = [
    ("Creature List", 4),
    ("List", 0),
    ("Door List", 8),
    ("TriggerList", 1),
    ("Encounter List", 7),
    ("WaypointList", 5),
    ("SoundList", 6),
    ("Placeable List", 9),
    ("StoreList", 0xb),
    ("AreaEffectList", 0xd),
];

impl<'a> Source<'a> {
    pub fn new(top: &'a Out) -> Source<'a> {
        let mut entries = HashMap::new();
        for (label, _) in LISTS {
            if let Some(F::List(items)) = top.get(label) {
                for e in items {
                    if let Some(id) = e.value("ObjectId") {
                        entries.entry((label, id)).or_insert(e);
                    }
                }
            }
        }
        Source { top, entries }
    }

    /// The entry of list `list` that had this object's id.
    pub fn entry(&self, list: &'static str, id: ObjectId) -> Option<&'a Out> {
        self.entries.get(&(list, id.0)).copied()
    }

    /// A struct field of the top-level struct.
    fn top_struct(&self, label: &str) -> Option<&'a Out> {
        match self.top.get(label)? {
            F::Struct(s) => Some(s),
            _ => None,
        }
    }
}

/// The area's music and ambient sounds ( reads them from a GIT's AreaProperties
/// with ReadFieldINT, defaults the values held; writes them, the volumes as bytes
/// widened to INT). Not held by tsl-world's Area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AreaSound {
    pub music_delay: u32,
    pub music_day: u32,
    pub music_night: u32,
    pub music_battle: u32,
    pub ambient_day: u32,
    pub ambient_night: u32,
    pub ambient_day_volume: u8,
    pub ambient_night_volume: u8,
}

impl AreaSound {
    /// on an AreaProperties struct.
    pub fn load<R: Reader + ?Sized>(&mut self, r: &R, s: u32) {
        let int = |label: &str, at: &mut u32| *at = r.int(s, label, *at).1;
        int("MusicDelay", &mut self.music_delay);
        int("MusicDay", &mut self.music_day);
        int("MusicNight", &mut self.music_night);
        int("MusicBattle", &mut self.music_battle);
        int("AmbientSndDay", &mut self.ambient_day);
        int("AmbientSndNight", &mut self.ambient_night);
        self.ambient_day_volume = r.int(s, "AmbientSndDayVol", self.ambient_day_volume as u32).1 as u8;
        self.ambient_night_volume = r.int(s, "AmbientSndNitVol", self.ambient_night_volume as u32).1 as u8;
    }
}

/// LoadProperties on the GIT's AreaProperties struct: the area's escape, stealth XP
/// pending transition and sun fog colour, and its music (`sound`). Its quirks: RestrictMode is
/// read from the GIT's top-level struct (which never has it), DisableTransit isn't read, and
/// StealthXPCurrent defaults to the maximum. Returns whether the struct was there.
pub fn load_properties<R: Reader + ?Sized>(area: &mut Area, sound: &mut AreaSound, r: &R, top: u32) -> bool {
    let Some(s) = r.struct_from_struct(top, b"AreaProperties") else { return false };
    area.unescapable = r.byte(s, "Unescapable", area.unescapable as u8).1 as u32;
    area.restrict_mode = r.byte(top, "RestrictMode", area.restrict_mode as u8).1 as u32;
    // and : the maximum (the current lowered to it), then the current
    // (at most the maximum).
    area.stealth_xp_max = r.dword(s, "StealthXPMax", area.stealth_xp_max).1;
    area.stealth_xp_current = area.stealth_xp_current.min(area.stealth_xp_max);
    area.stealth_xp_current = r.dword(s, "StealthXPCurrent", area.stealth_xp_max).1.min(area.stealth_xp_max);
    area.stealth_xp_loss = r.dword(s, "StealthXPLoss", area.stealth_xp_loss).1;
    area.stealth_xp_enabled = r.byte(s, "StealthXPEnabled", area.stealth_xp_enabled as u8).1 as u32;
    area.trans_pending = r.byte(s, "TransPending", area.trans_pending as u8).1 as u32;
    area.trans_pend_next = r.byte(s, "TransPendNextID", area.trans_pend_next).1;
    area.trans_pend_current = r.byte(s, "TransPendCurrID", area.trans_pend_current).1;
    area.sun.fog_color = r.dword(s, "SunFogColor", area.sun.fog_color).1;
    sound.load(r, s);
    true
}

/// An area's objects in the order SaveGIT writes them (the area's list order), by kind.
#[derive(Default)]
pub struct Objects<'a> {
    pub creatures: Vec<&'a Creature>,
    pub items: Vec<&'a Item>,
    pub doors: Vec<&'a Door>,
    pub triggers: Vec<&'a Trigger>,
    pub encounters: Vec<&'a Encounter>,
    pub waypoints: Vec<&'a Waypoint>,
    pub sounds: Vec<&'a Sound>,
    pub placeables: Vec<&'a Placeable>,
    pub stores: Vec<&'a Store>,
    pub area_effects: Vec<&'a AreaOfEffect>,
}

/// An object's SWVarTable from its variables' bytes (`locals::Image`: five
/// 32-bit words of booleans, then 32 numbers): BitArray and ByteArray.
pub fn sw_var_table(image: &[u8]) -> Out {
    let mut sw = Out::new(0);
    let at = |i: usize| image.get(i).copied().unwrap_or(0);
    let words = (0..5).map(|w| {
        let mut e = Out::new(0);
        e.dword("Variable", u32::from_le_bytes([at(4 * w), at(4 * w + 1), at(4 * w + 2), at(4 * w + 3)]));
        e
    });
    sw.list("BitArray", words.collect());
    let bytes = (0..32).map(|b| {
        let mut e = Out::new(0);
        e.byte("Variable", at(0x14 + b) as u32);
        e
    });
    sw.list("ByteArray", bytes.collect());
    sw
}

/// A variable table as a new object's is: no variables, and the
/// SWVarTable's 5 DWORDs of booleans and 32 bytes of numbers, all 0.
pub fn fresh_variables(w: &mut Out) {
    w.list("VarTable", Vec::new());
    let mut sw = Out::new(0);
    let element = |kind_byte: bool| {
        let mut e = Out::new(0);
        if kind_byte {
            e.byte("Variable", 0);
        } else {
            e.dword("Variable", 0);
        }
        e
    };
    sw.list("BitArray", (0..5).map(|_| element(false)).collect());
    sw.list("ByteArray", (0..32).map(|_| element(true)).collect());
    w.structure("SWVarTable", sw);
}

/// SaveObjectState for an object the list savers write it after: its carried state (effects,
/// variables, actions, Commandable), or a new object's (none of them, commandable).
fn state(w: &mut Out, ctx: &Ctx) {
    if ctx.carried.is_some() {
        object_state(w, ctx, None);
    } else {
        w.list("EffectList", Vec::new());
        fresh_variables(w);
        w.list("ActionList", Vec::new());
        w.byte("Commandable", 1);
    }
}

/// Explored map fog-of-war grid (CSWSAreaMap::GetMapData / SaveMaps / LoadMaps).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AreaMapData {
    pub data: Vec<u32>,
    pub res_x: i32,
    pub res_y: i32,
}

/// LoadMaps on the GIT's AreaMap struct.
pub fn load_map<R: Reader + ?Sized>(r: &R, top: u32) -> Option<AreaMapData> {
    let s = r.struct_from_struct(top, b"AreaMap")?;
    let res_x = r.int(s, "AreaMapResX", 0).1 as i32;
    let res_y = r.int(s, "AreaMapResY", 0).1 as i32;
    let size = r.dword(s, "AreaMapDataSize", 0).1;
    if size == 0 || res_x <= 0 || res_y <= 0 {
        return None;
    }
    let (found, bytes) = r.void(s, b"AreaMapData", size);
    if found == 0 {
        return None;
    }
    let data = bytes.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    Some(AreaMapData { data, res_x, res_y })
}

/// SaveMaps: the AreaMap struct (id 0x65) with AreaMapResX, AreaMapResY
/// AreaMapDataSize (4 * dwords) and AreaMapData (VOID).
pub fn save_map(w: &mut Out, map: &AreaMapData) {
    if map.data.is_empty() || map.res_x <= 0 || map.res_y <= 0 {
        return;
    }
    let mut m = Out::new(0x65);
    m.int("AreaMapResX", map.res_x as u32);
    m.int("AreaMapResY", map.res_y as u32);
    let bytes: Vec<u8> = map.data.iter().flat_map(|word| word.to_le_bytes()).collect();
    m.dword("AreaMapDataSize", bytes.len() as u32);
    m.void("AreaMapData", &bytes);
    w.structure("AreaMap", m);
}

/// What SaveGIT needs besides the objects.
pub struct GitCtx<'a> {
    pub rules: &'a dyn Rules,
    pub source: Option<&'a Source<'a>>,
    pub sound: AreaSound,
    pub area_map: Option<&'a AreaMapData>,
    /// Another object's position (an area of effect following a creature).
    pub position_of: &'a dyn Fn(ObjectId) -> Option<[u32; 3]>,
}

/// A list saver's host (tsl-module's `area_runtime::save::save_list`, SaveCreatures...
/// SaveAreaEffects): the objects SaveGIT filed into the list, named to the standalone flow by their index
/// each found (they are the area's), each element an `Out` of the list's struct id. What
/// tsl-world doesn't hold: a creature's (an owner it follows) is answered 0.
struct ListRun<'a, T> {
    objects: &'a [&'a T],
    label: &'static str,
    object_id: &'a dyn Fn(&T) -> ObjectId,
    save: &'a dyn Fn(&T, &Ctx) -> Out,
    party: &'a dyn Fn(&T) -> u32,
    corpse: &'a dyn Fn(&T) -> u32,
    g: &'a GitCtx<'a>,
    base: Ctx<'a>,
    elements: Vec<Out>,
}

impl<'a, T> ListRun<'a, T> {
    fn ctx(&self, index: u32) -> Ctx<'a> {
        let oid = (self.object_id)(self.objects[index as usize]);
        self.base.with(self.g.source.and_then(|s| s.entry(self.label, oid)))
    }
}

impl<T> tsl_module::area_runtime::save::SaveList for ListRun<'_, T> {
    type Element = usize;
    fn add_list(&mut self, _label: &str) {}
    fn found(&mut self, index: u32) -> bool {
        (index as usize) < self.objects.len()
    }
    fn object_id(&mut self, _: tsl_module::area_runtime::save::List, index: u32) -> u32 {
        (self.object_id)(self.objects[index as usize]).0
    }
    fn creature_party(&mut self, index: u32) -> (u32, u32) {
        ((self.party)(self.objects[index as usize]), 0)
    }
    fn placeable_corpse(&mut self, index: u32) -> u32 {
        (self.corpse)(self.objects[index as usize])
    }
    fn add_element(&mut self, struct_id: u32) -> usize {
        self.elements.push(Out::new(struct_id));
        self.elements.len() - 1
    }
    fn write_object_id(&mut self, e: usize, value: u32) {
        self.elements[e].dword("ObjectId", value);
    }
    fn save(&mut self, _: tsl_module::area_runtime::save::List, index: u32, e: usize) {
        let ctx = self.ctx(index);
        let fields = (self.save)(self.objects[index as usize], &ctx).fields;
        self.elements[e].fields.extend(fields);
    }
    fn save_object_state(&mut self, _: tsl_module::area_runtime::save::List, index: u32, e: usize) {
        let ctx = self.ctx(index);
        let mut element = std::mem::replace(&mut self.elements[e], Out::new(0));
        state(&mut element, &ctx);
        self.elements[e] = element;
    }
}

/// A creature's party flag, a placeable's corpse flag, for the kinds that have none.
fn zero<T>(_: &T) -> u32 {
    0
}

/// One list through the standalone saver (ObjectId, the object's saver, then the object state for all
/// but creatures; party members and corpses skipped), added to `w` as its label.
#[allow(clippy::too_many_arguments)]
fn list<T>(
    w: &mut Out,
    which: tsl_module::area_runtime::save::List,
    objects: &[&T],
    object_id: &dyn Fn(&T) -> ObjectId,
    save: &dyn Fn(&T, &Ctx) -> Out,
    party: &dyn Fn(&T) -> u32,
    corpse: &dyn Fn(&T) -> u32,
    g: &GitCtx,
) {
    let label = which.saver().label;
    let base = Ctx { position_of: g.position_of, ..Ctx::new(g.rules) };
    let mut run = ListRun { objects, label, object_id, save, party, corpse, g, base, elements: Vec::new() };
    let ids: Vec<u32> = (0..objects.len() as u32).collect();
    tsl_module::area_runtime::save::save_list(&mut run, which, &ids);
    w.list(label, run.elements);
}

/// CSWSArea::SaveGIT's GFF, as its top-level struct.
pub fn save_git(area: &Area, objects: &Objects, g: &GitCtx) -> Out {
    let mut w = Out::new(u32::MAX);
    match g.source {
        Some(src) if src.top.get("VarTable").is_some() || src.top.get("SWVarTable").is_some() => {
            if let Some(f) = src.top.get("VarTable") {
                w.push("VarTable", f.clone());
            } else {
                w.list("VarTable", Vec::new());
            }
            if let Some(f) = src.top.get("SWVarTable") {
                w.push("SWVarTable", f.clone());
            } else {
                w.structure("SWVarTable", sw_var_table(&[]));
            }
        }
        _ => fresh_variables(&mut w),
    }
    w.byte("CurrentWeather", area.current_weather as u32);
    w.byte("WeatherStarted", area.weather_started);
    w.byte("TransPending", area.trans_pending);
    w.byte("TransPendNextID", area.trans_pend_next as u32);
    w.byte("TransPendCurrID", area.trans_pend_current as u32);
    use tsl_module::area_runtime::save::List;
    list(&mut w, List::Creatures, &objects.creatures, &|c: &Creature| c.object.id, &|c, ctx| {
        let mut e = Out::new(0);
        c.save_into(&mut e, ctx);
        e
    }, &|c| c.party_member, &zero, g);
    list(&mut w, List::Items, &objects.items, &|i: &Item| i.object.id, &|i, ctx| {
        let mut e = Out::new(0);
        i.save_into(&mut e, ctx);
        e
    }, &zero, &zero, g);
    list(&mut w, List::Doors, &objects.doors, &|d: &Door| d.object.id, &|d, ctx| d.save(ctx), &zero, &zero, g);
    list(&mut w, List::Triggers, &objects.triggers, &|t: &Trigger| t.object.id, &|t, _| t.save(), &zero, &zero, g);
    list(&mut w, List::Encounters, &objects.encounters, &|e: &Encounter| e.object.id, &|e, ctx| e.save(ctx), &zero, &zero, g);
    list(&mut w, List::Waypoints, &objects.waypoints, &|p: &Waypoint| p.object.id, &|p, _| p.save(), &zero, &zero, g);
    list(&mut w, List::Sounds, &objects.sounds, &|s: &Sound| s.object.id, &|s, _| s.save(), &zero, &zero, g);
    list(&mut w, List::Placeables, &objects.placeables, &|p: &Placeable| p.object.id, &|p, ctx| p.save(ctx), &zero, &|p| p.is_corpse, g);
    list(&mut w, List::Stores, &objects.stores, &|s: &Store| s.object.id, &|s, ctx| repository_order(s, ctx.carried).save(ctx), &zero, &zero, g);
    list(&mut w, List::AreaEffects, &objects.area_effects, &|a: &AreaOfEffect| a.object.id, &|a, ctx| a.save(ctx), &zero, &zero, g);
    save_properties(&mut w, area, &g.sound);
    // SaveMaps: live explored fog-of-war data when present, else carried from the source GIT.
    if let Some(map) = g.area_map.filter(|m| !m.data.is_empty() && m.res_x > 0 && m.res_y > 0) {
        save_map(&mut w, map);
    } else if let Some(map) = g.source.and_then(|s| s.top_struct("AreaMap")) {
        w.structure("AreaMap", map.clone());
    }
    // SavePlaceableCameras: the area's cameras (the GUI's list, which LoadPlaceableCameras filled from the
    // GIT's CameraList: the source's), each element (struct 0xe) written in this order, not the module GIT's.
    let cameras = match g.source.and_then(|s| s.top.get("CameraList")) {
        Some(F::List(elements)) => elements.iter().map(save_placeable_camera).collect(),
        _ => Vec::new(),
    };
    w.list("CameraList", cameras);
    w
}

/// One CameraList element as SavePlaceableCameras writes it: CameraID, Position, Orientation, Pitch, Height,
/// FieldOfView, MicRange.
fn save_placeable_camera(camera: &Out) -> Out {
    use crate::gff::{FLOAT, INT, ORIENTATION, VECTOR};
    let mut e = Out::new(0xe);
    let why = "a placeable camera's value the source GIT did not hold";
    for (label, kind) in [("CameraID", INT), ("Position", VECTOR), ("Orientation", ORIENTATION), ("Pitch", FLOAT), ("Height", FLOAT), ("FieldOfView", FLOAT), ("MicRange", FLOAT)] {
        e.carry(label, Some(camera), kind, why);
    }
    e
}

/// A store's items in the order LoadStore leaves its repository. tsl-world's loader now works
/// the order out itself (`Load::store_items`: the ItemList by cost, highest first, then each
/// added from the cheapest by, with GetCost from AddCost), so the store is saved
/// as it is held; `carried`'s per-item Cost (what GetCost gave when the store was saved) isn't
/// needed for the order any more.
pub fn repository_order(store: &Store, _carried: Option<&Out>) -> Store {
    store.clone()
}

/// SaveProperties: AreaProperties (struct 100): the music and ambience
/// then the area's own fields.
pub fn save_properties(w: &mut Out, area: &Area, sound: &AreaSound) {
    let mut p = Out::new(100);
    for (label, v) in [
        ("MusicDelay", sound.music_delay),
        ("MusicDay", sound.music_day),
        ("MusicNight", sound.music_night),
        ("MusicBattle", sound.music_battle),
        ("AmbientSndDay", sound.ambient_day),
        ("AmbientSndNight", sound.ambient_night),
        ("AmbientSndDayVol", sound.ambient_day_volume as u32),
        ("AmbientSndNitVol", sound.ambient_night_volume as u32),
    ] {
        p.push(label, F::Value(INT, v));
    }
    p.byte("Unescapable", area.unescapable);
    p.byte("DisableTransit", area.disable_transit);
    p.byte("RestrictMode", area.restrict_mode);
    p.dword("StealthXPMax", area.stealth_xp_max);
    p.dword("StealthXPCurrent", area.stealth_xp_current);
    p.dword("StealthXPLoss", area.stealth_xp_loss);
    p.byte("StealthXPEnabled", area.stealth_xp_enabled);
    p.byte("TransPending", area.trans_pending);
    p.byte("TransPendNextID", area.trans_pend_next as u32);
    p.byte("TransPendCurrID", area.trans_pend_current as u32);
    p.dword("SunFogColor", area.sun.fog_color);
    w.structure("AreaProperties", p);
}

/// CSWSArea::AddObjectToArea's order: each object, in the order
/// they're added, inserted where GetFirstObjectIndiceByX's binary search finds the first one at
/// or past its x (or at the end). Returns the indices of `xs` (float bits) in the list's order.
/// (`!(x <= at)` is the game's own test, a `jbe` after an x87 compare: a NaN goes right.)
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn area_order(xs: &[u32]) -> Vec<usize> {
    let mut order: Vec<usize> = Vec::with_capacity(xs.len());
    for (i, &x) in xs.iter().enumerate() {
        let x = f32::from_bits(x);
        let count = order.len() as i32;
        let (mut low, mut high) = (0i32, count - 1);
        let mut found = None;
        while low < high || low == count - 1 {
            let middle = (low + high) >> 1;
            let at = f32::from_bits(xs[order[middle as usize]]);
            if !(x <= at) {
                low = middle + 1;
            } else if middle == high {
                found = Some(middle as usize);
                break;
            } else {
                high = middle;
            }
        }
        if found.is_none() && low == high && count > 0 {
            found = Some(low as usize);
        }
        match found {
            Some(at) => order.insert(at, i),
            None => order.push(i),
        }
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    /// table of a new object (all zero) is the table of its variables' bytes.
    #[test]
    fn a_variable_table_of_zeros_is_a_new_objects() {
        let mut fresh = Out::new(0);
        fresh_variables(&mut fresh);
        assert_eq!(fresh.get("SWVarTable"), Some(&F::Struct(sw_var_table(&[0; 52]))));
        let mut image = [0u8; 52];
        image[0] = 0x20;
        image[0x14 + 2] = 7;
        let t = sw_var_table(&image);
        let Some(F::List(bits)) = t.get("BitArray") else { panic!() };
        let Some(F::List(bytes)) = t.get("ByteArray") else { panic!() };
        assert_eq!((bits.len(), bytes.len(), bits[0].value("Variable"), bytes[2].value("Variable")), (5, 32, Some(0x20), Some(7)));
    }

    #[test]
    fn equal_xs_come_out_reversed() {
        let xs = [2.0f32, 1.0, 2.0, 3.0, 1.0].map(f32::to_bits);
        assert_eq!(area_order(&xs), vec![4, 1, 2, 0, 3]);
    }

    #[test]
    fn area_map_round_trips_through_save_git_gff() {
        let area = Area::new(ObjectId(1));
        let map = AreaMapData { data: vec![0x0000_00ff, 0x1234_5678, 0xdead_beef], res_x: 16, res_y: 8 };
        let no_pos = |_| None;
        let g = GitCtx { rules: &crate::rules::NoRules, source: None, sound: AreaSound::default(), area_map: Some(&map), position_of: &no_pos };
        let out = save_git(&area, &Objects::default(), &g);
        let bytes = super::super::gff::write_gff(b"GIT ", &out);
        let file = crate::gff::File::new(&bytes).expect("valid GFF");
        assert_eq!(load_map(&file, 0), Some(map));
    }
}
