//! Handles: an object is its simulation id; a feat its feat.2da row + 1, a base item its
//! baseitems.2da row + 1; a found item property 1 + its byte; the client's area and scene, the
//! server app, module and area are 1 (there is one of each); a Gob is its scene instance + 1.
//!
//! What the viewer does its own way:
//! - ParseStr runs when the name is shown (play_ui.rs' resolver parses an entry's text holding a
//! token, for the player), not inside the builder; the talk table's ParseStr words are not kept.
//! - The builders the package does not own (the door's, the placeable's, the trigger's, Attack, the
//! hostile powers) are target_lists.rs's and action_lists.rs's, their entries written in as the
//! game's SetSize and copy would leave them ([`push`]).
//! - The line of sight's scene test is scene_frame.rs `segment` over the walkmesh's rooms (the
//! room's box from its AABB root, its faces through tsl-walkmesh's any-material trace in place of
//! over the room's Gob) and the scene's instances (hit_check.rs `gob_tested` with the
//! record's flags, Scene::instance_ray), an instance passed over when its root is on the ignore
//! list; an object's model 0xff is its root instance, 0xfe none (the head hangs off the root).
//! - cool-down is not counted down anywhere the viewer knows:
//! it answers 0. The tutorial asks are logged and answer 0 (no pop-up shown).

use glam::Vec3;
use tsl_formats::exo::{ExoResRef, ExoString};
use tsl_render::action_lists::{Act, Entry, Name};
use tsl_render::aur_math::V3;
use tsl_render::hit_check::HitInfo;
use tsl_render::hud_builders::{self as hb, BuildHost, Builder, EntryList, ExeEntry, TargetHost};
use tsl_render::hud_entry_calls::CallHost;
use tsl_render::scene::Scene;
use tsl_render::scene_frame::SegmentHost;
use tsl_render::sight::{SightHost, SightRecord, TraceHost};
use tsl_render::target_lists::{self, ItemIn, PlayerIn};
use tsl_sim::Thing;
use tsl_walkmesh::HitReport;
use tsl_world::ObjectId;
use tsl_world::rules::{Table, int_value};

use crate::gui::ResHost;
use crate::menu_data;
use crate::playsim::PlaySim;

/// A resref's 16 bytes as GetIcon / CSWFeat hold it.
fn resref16(text: &str) -> [u8; 16] {
    let mut b = [0u8; 16];
    let t = text.as_bytes();
    let n = t.len().min(16);
    b[..n].copy_from_slice(&t[..n]);
    b
}

/// CSWRules::GetFeat over the rules tsl-world's LoadFeatInfo filled: the feat when its
/// row is in the table and its bit 4 (defined) is set.
fn feat_def(sim: &PlaySim, feat: u16) -> Option<&tsl_world::rules_load::Feat> {
    let feats = &sim.runner.server.rules.rule_tables.as_ref()?.level_rules.as_ref()?.feats;
    feats.get(feat as usize).filter(|f| f.flags & 0x10 != 0)
}

/// The callback address an entry of the viewer's `act` holds (the door's and placeable's Bash and
/// Security told apart by `door`).
pub fn code_of(act: Act, door: bool) -> u32 {
    match act {
        Act::None => 0,
        Act::Cast => hb::callback::CAST,
        Act::HostileCast => hb::callback::HOSTILE_CAST,
        Act::FeatAttack => hb::callback::FEAT_ATTACK,
        Act::Attack => hb::callback::ATTACK,
        Act::Throw => hb::callback::THROW,
        Act::UseItem => hb::callback::USE_ITEM,
        Act::Medical => hb::callback::MEDICAL,
        Act::Form => 0x0077_d120,
        Act::Bash => {
            if door {
                0x0087_bd10
            } else {
                0x0084_1d40
            }
        }
        Act::DoorSaber => 0x0087_bad0,
        Act::Security => {
            if door {
                0x0087_bca0
            } else {
                0x0084_2750
            }
        }
        Act::SecurityItem => 0x007f_23f0,
        Act::PlotItem => 0x0084_2b90,
        Act::SetMine => 0x0084_2bd0,
        Act::DisableMine => 0x0087_f2d0,
        Act::RecoverMine => 0x0087_f330,
        Act::Implant => 0x0077_a470,
        Act::AiScript => 0x0077_d890,
    }
}

/// An entry of a builder the package does not own written into the list as the game's builders
/// write one: SetSize(count + 1), then its name, id, callback, object, icon, flags and stack.
pub fn push(list: &mut EntryList, e: &Entry, name: &[u8], door: bool) {
    let at = list.count.max(0) as usize;
    list.set_size(list.count + 1, &mut || 0);
    let x: &mut ExeEntry = &mut list.data[at];
    x.name.assign(&ExoString::from_cstr(Some(name)));
    x.id = e.id;
    x.callback = [code_of(e.act, door), 0, 0, 0];
    x.object = e.target;
    let mut icon = ExoResRef::new();
    icon.assign_cstr(Some(e.icon.as_bytes()));
    x.icon = icon;
    x.flags = (x.flags & !0x1f) | (e.flags & 0x1f);
    x.count = e.count;
}

/// The entries of a list as the viewer's menus read them, the Act told by the callback.
pub fn entries(list: &EntryList) -> Vec<Entry> {
    list.entries()
        .iter()
        .map(|x| {
            let mut e = x.to_entry();
            if e.act == Act::None {
                e.act = act_of_code(x.callback[0]);
            }
            e
        })
        .collect()
}

/// `TSL_HUD_TRACE=1`: the lists' entries (id, icon, usable bit and reason, callback, object, stack,
/// name), printed when they change.
pub fn trace(what: &'static str, lists: &[Vec<Entry>]) {
    if std::env::var_os("TSL_HUD_TRACE").is_none() {
        return;
    }
    static LAST: std::sync::Mutex<Vec<(&'static str, String)>> = std::sync::Mutex::new(Vec::new());
    let text: Vec<String> = lists
        .iter()
        .enumerate()
        .map(|(i, l)| format!("list {i}: [{}]", l.iter().map(|e| format!("{:#x} {} flags {:#x} {:?} on {:#x} x{} {:?}", e.id, e.icon, e.flags, e.act, e.target, e.count, e.text.as_deref().unwrap_or(""))).collect::<Vec<_>>().join("; ")))
        .collect();
    let text = text.join(" | ");
    let mut last = LAST.lock().unwrap();
    match last.iter_mut().find(|(w, _)| *w == what) {
        Some((_, t)) if *t == text => return,
        Some((_, t)) => *t = text.clone(),
        None => last.push((what, text.clone())),
    }
    println!("hud: {what}: {text}");
}

/// The other builders' callbacks back to the viewer's `Act`.
fn act_of_code(code: u32) -> Act {
    match code {
        0x0077_d120 => Act::Form,
        0x0087_bd10 | 0x0084_1d40 => Act::Bash,
        0x0087_bad0 => Act::DoorSaber,
        0x0087_bca0 | 0x0084_2750 => Act::Security,
        0x007f_23f0 => Act::SecurityItem,
        0x0084_2b90 => Act::PlotItem,
        0x0084_2bd0 => Act::SetMine,
        0x0087_f2d0 => Act::DisableMine,
        0x0087_f330 => Act::RecoverMine,
        0x0077_a470 => Act::Implant,
        0x0077_d890 => Act::AiScript,
        _ => Act::None,
    }
}

/// The builders' host over the simulation for the player character `player`.
pub struct SimBuild<'a> {
    pub sim: &'a PlaySim,
    pub host: &'a ResHost,
    pub player: u32,
    /// inputs (hud_actions.rs `usable_kind`).
    pub hit_points: (i16, i16),
    pub demolitions: bool,
    /// The hostile powers for the target menu's list 1.
    pub hostile: &'a [Entry],
    /// What the other builders read of the player and the party (hud_target.rs's, worked out
    /// before: the skill ranks need the simulation mutably).
    pub player_in: PlayerIn,
    pub items: Vec<ItemIn>,
    pub security_icon: String,
}

impl<'a> SimBuild<'a> {
    /// The host for `player`'s lists, the other builders' inputs left empty (hud_target.rs fills
    /// them for the target menu).
    pub fn new(sim: &'a PlaySim, host: &'a ResHost, player: u32) -> SimBuild<'a> {
        SimBuild { sim, host, player, hit_points: (0, 0), demolitions: false, hostile: &[], player_in: PlayerIn::default(), items: Vec::new(), security_icon: String::new() }
    }

    fn item(&self, id: u32) -> Option<&tsl_world::Item> {
        menu_data::find_item(&self.sim.runner, self.player, id)
    }

    fn restricted(&self) -> bool {
        self.sim.runner.server.area_header.restrict_mode != 0
    }

    fn thing(&self, id: u32) -> Option<&Thing> {
        self.sim.runner.server.area.as_ref()?.get(ObjectId(id))
    }

    /// A name from the talk table.
    fn talk(&self, strref: u32) -> Vec<u8> {
        self.host.talk(strref)
    }

    /// The name an entry of the other builders shows (their GUI strings, a grenade's item).
    fn name_of(&self, e: &Entry) -> Vec<u8> {
        if let Some(t) = &e.text {
            return t.as_bytes().to_vec();
        }
        match e.name {
            Name::None => Vec::new(),
            Name::Strref(r) => self.talk(r),
            Name::Plain | Name::Item { .. } | Name::Counted => self.item(e.id & !tsl_render::action_lists::ITEM_ENTRY).map(|i| menu_data::loc_text(self.host, &i.localized_name)).unwrap_or_default(),
            Name::Feat { strref, .. } => self.talk(strref),
        }
    }

    /// launcher: an ItemType 0x30 item in slot 0x100 or 0x80.
    fn launcher(&self) -> bool {
        let r = &self.sim.runner;
        [0x100, 0x80].iter().any(|&s| menu_data::equipped(r, self.player, s).is_some_and(|i| menu_data::base_int(r, i.base_item, "itemtype") == 0x30))
    }

    fn grenades(&mut self, out: &mut EntryList, target: u32, counted: bool) {
        let ids: Vec<u32> = menu_data::loose_items(&self.sim.runner, self.player).iter().map(|i| i.object.id.0).collect();
        for id in ids {
            let player = self.player;
            hb::grenade_entry(self, player, out, id, target, counted);
        }
    }
}

impl BuildHost for SimBuild<'_> {
    fn id_of(&self, object: u32) -> u32 {
        object
    }
    fn client_stats(&self, creature: u32) -> u32 {
        creature
    }
    fn server_stats(&self, server: u32) -> u32 {
        server
    }
    fn restrict_mode(&self, _area: u32) -> u32 {
        u32::from(self.restricted())
    }
    fn client_item_base(&self, item: u32) -> u32 {
        self.item(item).map_or(u32::MAX, |i| i.base_item)
    }
    fn base_ranged(&self, base: u32) -> u8 {
        int_value(&self.sim.runner.server.rules, Table::BaseItems, base.wrapping_sub(1) as i32, "rangedweapon").unwrap_or(0) as u8
    }
    fn base_item_type(&self, base: u32) -> u8 {
        menu_data::base_int(&self.sim.runner, base.wrapping_sub(1), "itemtype") as u8
    }
    fn feat_strref(&self, feat: u32) -> u32 {
        feat_def(self.sim, feat.wrapping_sub(1) as u16).map_or(u32::MAX, |f| f.name as u32)
    }
    fn feat_icon(&self, feat: u32) -> [u8; 16] {
        feat_def(self.sim, feat.wrapping_sub(1) as u16).map_or([0; 16], |f| f.icon)
    }
    fn item_id(&self, item: u32) -> u32 {
        item
    }
    fn item_stack(&self, item: u32) -> i32 {
        self.item(item).map_or(0, |i| i.stack_size as i32)
    }
    fn property_byte(&self, property: u32) -> u8 {
        property.wrapping_sub(1) as u8
    }
    fn server_creature(&mut self, creature: u32) -> u32 {
        if menu_data::creature(&self.sim.runner, creature).is_some() { creature } else { 0 }
    }
    fn has_feat(&mut self, stats: u32, feat: u16) -> bool {
        crate::hud_actions::has_feat(self.sim, stats, feat)
    }
    fn client_has_feat(&mut self, stats: u32, feat: u16) -> bool {
        crate::hud_actions::has_feat(self.sim, stats, feat)
    }
    fn get_feat(&mut self, feat: u16) -> u32 {
        if feat_def(self.sim, feat).is_some() { u32::from(feat) + 1 } else { 0 }
    }
    fn gui_string(&mut self, strref: u32) -> ExoString {
        ExoString::from_cstr(Some(&self.talk(strref)))
    }
    fn feat_name(&mut self, feat: u32) -> ExoString {
        let strref = self.feat_strref(feat);
        ExoString::from_cstr(Some(&self.talk(strref)))
    }
    fn global_number(&mut self, name: &[u8]) -> i8 {
        let globals = &self.sim.runner.server.globals;
        let name = String::from_utf8_lossy(name);
        tsl_nwscript::commands::globals::name_arg(&name).map_or(0, |n| globals.get(&n, tsl_nwscript::commands::globals::Kind::Number) as i8)
    }
    fn area(&mut self, _server: u32) -> u32 {
        1
    }
    fn equipped_item_id(&mut self, creature: u32, slot: u32) -> u32 {
        menu_data::equipped(&self.sim.runner, creature, slot).map_or(hb::INVALID, |i| i.object.id.0)
    }
    fn client_object(&mut self, id: u32) -> u32 {
        if self.item(id).is_some() { id } else { 0 }
    }
    fn as_item(&mut self, object: u32) -> u32 {
        if self.item(object).is_some() { object } else { 0 }
    }
    fn base_item(&mut self, base: u32) -> u32 {
        if base == u32::MAX { 0 } else { base + 1 }
    }
    fn usable_filter(&mut self, creature: u32, item: u32, equipped: u32, kind: u8) -> bool {
        let Some(it) = self.item(item) else { return false };
        let _ = equipped;
        crate::hud_actions::usable_kind(self.sim, creature, it, kind, self.hit_points, self.demolitions)
    }
    fn grenade_filter(&mut self, _creature: u32, item: u32) -> bool {
        let Some(it) = self.item(item) else { return false };
        let itemtype = menu_data::base_int(&self.sim.runner, it.base_item, "itemtype");
        target_lists::grenade(itemtype, self.restricted(), self.launcher())
    }
    fn player_language(&mut self) -> u32 {
        0
    }
    fn item_name(&mut self, item: u32, _language: u32, out: &mut ExoString) {
        let text = self.item(item).map(|i| menu_data::loc_text(self.host, &i.localized_name)).unwrap_or_default();
        out.assign_cstr(Some(&text));
    }
    fn item_icon(&mut self, item: u32) -> [u8; 16] {
        resref16(&self.item(item).map(|i| menu_data::item_icon(&self.sim.runner, i)).unwrap_or_default())
    }
    fn item_base(&mut self, item: u32) -> u32 {
        self.item(item).map_or(0, |i| i.base_item + 1)
    }
    fn item_property(&mut self, item: u32, kind: u16, _subtype: u16) -> (bool, u32) {
        match self.item(item).and_then(|it| crate::hud_actions::property(it, kind)) {
            Some(p) => (true, 1 + (p.useable & 0xff)),
            // the engine reads its uninitialised local: here a property byte of 0.
            None => (false, 1),
        }
    }
    fn player_character(&mut self) -> u32 {
        self.player
    }
    fn set_parse_object(&mut self, _object: u32) {}
    fn object_gender(&mut self) -> u8 {
        0
    }
    fn set_parse_gender(&mut self, _gender: u8) {}
    fn set_parse_flag(&mut self) {}
    fn parse_str(&mut self, _text: &mut ExoString) {
        // Parsed when shown (play_ui.rs), for the player.
    }
}

impl TargetHost for SimBuild<'_> {
    fn category(&mut self, _player: u32, target: u32) -> u32 {
        target_lists::category(crate::hud_target::kind_of(self.sim, target), false)
    }
    fn cast(&mut self, object: u32, slot: u32) -> u32 {
        let fits = matches!((self.thing(object), slot), (Some(Thing::Creature(_)), 0x2c) | (Some(Thing::Door(_)), 0x14) | (Some(Thing::Trigger(_)), 0x3c) | (Some(Thing::Placeable(_)), 0x4c));
        if fits { object } else { 0 }
    }
    fn is_hostile(&mut self, placeable: u32) -> u32 {
        match self.thing(placeable) {
            Some(Thing::Placeable(p)) => u32::from(int_value(&self.sim.runner.server.rules, Table::Placeables, p.appearance as i32, "Hostile") == Some(1)),
            _ => 0,
        }
    }
    fn server_placeable(&mut self, placeable: u32) -> u32 {
        placeable
    }
    fn server_object(&mut self, object: u32) -> u32 {
        object
    }
    fn reputation(&mut self, server: u32, id: u32) -> i32 {
        self.sim.runner.reputation(server, id).unwrap_or(50)
    }
    fn builder(&mut self, at: Builder, this: u32, args: [u32; 3], list: &mut EntryList) {
        let index = args[1] as usize;
        let (items, player, icon) = (&self.items, self.player_in, self.security_icon.clone());
        let (made, door): (Vec<Entry>, bool) = match at {
            Builder::Door => {
                let d = crate::hud_target::door_in(self.sim, this);
                (target_lists::door_list(index, &d, &player, items, &icon, this), true)
            }
            Builder::Placeable => {
                let p = crate::hud_target::placeable_in(self.sim, this);
                (target_lists::placeable_list(index, &p, &player, items, &icon, this), false)
            }
            Builder::Trigger => {
                let hostile = match self.sim.runner.thing(this) {
                    Some(Thing::Trigger(t)) => {
                        let rep = self.sim.runner.reputation(this, self.player).unwrap_or(50);
                        let pf = self.sim.runner.creature_of(self.player).map(|c| c.data.stats.faction);
                        rep < 90 && pf != Some(t.faction)
                    }
                    _ => false,
                };
                (target_lists::trigger_list(index, player.demolitions, hostile, this), false)
            }
            Builder::Attack => (vec![Entry::with(target_lists::ATTACK, "i_attack", Act::Attack, this)], false),
            Builder::HostilePowers => (self.hostile.to_vec(), false),
            Builder::CreatureGrenades => {
                self.grenades(list, args[1], false);
                return;
            }
            Builder::PlaceableGrenades => {
                self.grenades(list, args[1], true);
                return;
            }
        };
        let mut made = made;
        target_lists::name_menu_entries(&mut made);
        for e in &made {
            let name = self.name_of(e);
            push(list, e, &name, door);
        }
    }
}

/// The callbacks' host over the simulation: the messages they would send (tsl-net's writers), the
/// combat modes they set, the lines to log.
pub struct SimCalls<'a> {
    pub sim: &'a PlaySim,
    pub player: u32,
    pub frames: Vec<Vec<u8>>,
    /// The creatures SetCombatMode(1) was called on.
    pub combat: Vec<u32>,
    pub lines: Vec<String>,
    /// form, for the caller's `form_select`.
    pub form: Option<u32>,
    /// What would answer an ask now (play_input.rs `tutorial_gate`); None answers every ask 0.
    pub gate: Option<crate::tutorial_window::Gate>,
    /// The asks the window took (row, the three ids), for the caller to hand it.
    pub asks: Vec<(u8, [u32; 3])>,
}

impl<'a> SimCalls<'a> {
    pub fn new(sim: &'a PlaySim, player: u32) -> SimCalls<'a> {
        SimCalls { sim, player, frames: Vec::new(), combat: Vec::new(), lines: Vec::new(), form: None, gate: None, asks: Vec::new() }
    }
}

impl CallHost for SimCalls<'_> {
    fn id_of(&self, object: u32) -> u32 {
        object
    }
    fn client_stats(&self, creature: u32) -> u32 {
        creature
    }
    fn race(&self, stats: u32) -> u16 {
        self.sim.runner.creature_of(stats).map_or(0, |c| c.data.stats.race)
    }
    fn position(&self, object: u32) -> [f32; 3] {
        self.sim.position(object).map_or([0.0; 3], |p| p.to_array())
    }
    fn party_combat(&self, creature: u32) -> u32 {
        // : a party member (SetInParty).
        u32::from(self.sim.runner.party_member(creature))
    }
    fn party_count(&self, _party: u32) -> i32 {
        menu_data::party(&self.sim.runner).len() as i32
    }
    fn base_item_type(&self, base: u32) -> u8 {
        menu_data::base_int(&self.sim.runner, base.wrapping_sub(1), "itemtype") as u8
    }
    fn form_select(&mut self, _this: u32, form: u32, _flag: u32) {
        self.form = Some(form);
    }
    fn message(&mut self) -> u32 {
        1
    }
    fn get_class(&mut self, stats: u32, slot: u8) -> u8 {
        let Some(c) = self.sim.runner.creature_of(stats) else { return 0xff };
        let r = &c.data.stats.rules;
        let n = (r.class_count as usize).min(r.classes.len());
        if (slot as usize) < n { r.classes[slot as usize].class } else { 0xff }
    }
    fn force_hostile(&mut self, spell: u32) -> bool {
        // C2DA::GetINTEntry(spell, "FORCEHOSTILE") on spells.2da: found.
        static SPELLS: std::sync::OnceLock<Option<tsl_world::c2da::C2da>> = std::sync::OnceLock::new();
        let table = SPELLS.get_or_init(|| {
            let ext = tsl_formats::ResType::from_extension("2da")?;
            let data = self.sim.runner.server.resman.read("spells", ext).ok().flatten()?;
            tsl_world::c2da::C2da::load(&data).ok()
        });
        table.as_ref().is_some_and(|t| t.int_entry(spell as i32, b"FORCEHOSTILE").1)
    }
    /// -> : 1 when the tutorial window takes it (the ask kept for the next client
    /// frame with its ids, `asks`), 0 with the reason it does not.
    fn tutorial(&mut self, kind: u8, a: u32, b: u32, c: u32) -> u32 {
        let answer = self.gate.as_ref().map_or(Err("the viewer's tutorial window is not up yet".to_string()), |g| g.answer(kind));
        match answer {
            Ok(()) => {
                self.asks.push((kind, [a, b, c]));
                self.lines.push(format!("ui: tutorial {kind:#x} asked: the tutorial window takes it, the callback's act waits for its answer"));
                1
            }
            Err(why) => {
                self.lines.push(format!("ui: tutorial {kind:#x} asked: not taken: {why}"));
                0
            }
        }
    }
    fn cast_send(&mut self, _this: u32, spell: u32, target: u32, location: [f32; 3], slot: u8) {
        self.frames.push(tsl_net::toserver::client::cast(spell, slot, 0, 0, 0, location, target));
    }
    fn device_send(&mut self, _message: u32, item: u32, target: u32, location: [f32; 3]) {
        self.frames.push(tsl_net::toserver::client::use_item(item, 0, 0, target, location));
    }
    fn set_combat_mode(&mut self, creature: u32, on: u32) {
        if on != 0 {
            self.combat.push(creature);
        }
    }
    fn get_feat(&mut self, feat: u16) -> u32 {
        if feat_def(self.sim, feat).is_some() { u32::from(feat) + 1 } else { 0 }
    }
    fn attack_message(&mut self, _message: u32, target: u32, feat: u16) {
        self.frames.push(tsl_net::toserver::client::attack(target, feat));
    }
    fn use_item_send(&mut self, _player: u32, item: u32, target: u32, location: [f32; 3]) {
        self.frames.push(tsl_net::toserver::client::use_item(item, 0, 0, target, location));
    }
    fn item_by_id(&mut self, id: u32) -> u32 {
        if menu_data::find_item(&self.sim.runner, self.player, id).is_some() { id } else { 0 }
    }
    fn item_base(&mut self, item: u32) -> u32 {
        menu_data::find_item(&self.sim.runner, self.player, item).map_or(0, |i| i.base_item + 1)
    }
    fn combat_timer(&mut self) -> u32 {
        0
    }
    fn set_combat_timer(&mut self, _value: u32) {}
    fn party(&mut self) -> u32 {
        1
    }
    fn party_character(&mut self, _party: u32, i: i32) -> u32 {
        menu_data::party(&self.sim.runner).get(i as usize).copied().unwrap_or(0)
    }
}

/// The line of sight's host over the simulation, --play's walkmesh and the scene.
pub struct SimSight<'a> {
    pub sim: &'a PlaySim,
    /// None: no scene at hand (the scene's test answers nothing).
    pub scene: Option<&'a Scene>,
    pub rooms: &'a tsl_walkmesh::Area,
    /// The looker's eye position when it is --play's player (its walking position), by id.
    pub player: Option<(u32, Vec3)>,
    pub flag_622c: u32,
}

impl SimSight<'_> {
    fn root_of(&self, object: u32) -> Option<usize> {
        let scene = self.scene?;
        self.sim.instance_of_object(object).map(|i| tsl_render::pick::root_instance(scene, i))
    }
}

impl TraceHost for SimSight<'_> {
    fn server_app(&self) -> u32 {
        1
    }
    fn module(&mut self, _app: u32) -> u32 {
        1
    }
    fn module_area(&mut self, _module: u32) -> u32 {
        u32::from(self.sim.runner.server.area.is_some())
    }
    fn room(&mut self, _area: u32, i: i32) -> u32 {
        if i >= 0 && (i as usize) < self.rooms.rooms.len() { i as u32 + 1 } else { 0 }
    }
    fn room_trace(&mut self, room: u32, from: V3, to: V3, report: &mut HitReport) -> bool {
        match self.rooms.room_mesh(room as usize - 1) {
            Some(mesh) => mesh.trace_any(from, to, report).unwrap_or(0) != 0,
            None => false,
        }
    }
    fn flag_622c(&self) -> u32 {
        self.flag_622c
    }
    fn set_flag_622c(&mut self, value: u32) {
        self.flag_622c = value;
    }
    fn scene_segment(&mut self, _scene: u32, from: V3, to: V3, record: &mut SightRecord) -> u32 {
        let Some(scene) = self.scene else { return 0 };
        let ignore: Vec<usize> = record.ignore.items.iter().filter(|&&g| g != 0).map(|&g| g as usize - 1).collect();
        let mut seg = SceneSegment { scene, rooms: self.rooms, ignore };
        let mut default = HitInfo::new(0, tsl_render::scene_hits::MATERIALS, 0);
        tsl_render::scene_frame::segment(&mut seg, 0, from, to, None, Some(&mut record.info), &mut default)
    }
}

impl SightHost for SimSight<'_> {
    fn position(&self, object: u32) -> V3 {
        match self.player {
            Some((id, at)) if id == object => at.to_array(),
            _ => self.sim.position(object).map_or([0.0; 3], |p| p.to_array()),
        }
    }
    fn scene_of(&self, _creature: u32) -> u32 {
        1
    }
    fn see_height(&mut self, object: u32) -> f64 {
        f64::from(crate::play_input::PlayInput::see_height(self.sim, object))
    }
    fn model(&mut self, object: u32, part: u8) -> u32 {
        if part != 0xff {
            return 0;
        }
        self.root_of(object).map_or(0, |i| i as u32 + 1)
    }
    fn gob_object(&mut self, gob: u32) -> u32 {
        if gob == 0 {
            return 0;
        }
        self.sim.object_of_instance(gob as usize - 1).unwrap_or(0)
    }
    fn cast(&mut self, object: u32, slot: u32) -> u32 {
        let thing = self.sim.runner.server.area.as_ref().and_then(|a| a.get(ObjectId(object)));
        match (thing, slot) {
            (Some(Thing::Door(_)), 0x14) | (Some(Thing::Placeable(_)), 0x4c) => object,
            _ => 0,
        }
    }
    fn server_door(&mut self, door: u32) -> u32 {
        door
    }
    fn open_state(&self, server: u32) -> u8 {
        match self.sim.runner.server.area.as_ref().and_then(|a| a.get(ObjectId(server))) {
            Some(Thing::Door(d)) => d.open_state,
            _ => 0,
        }
    }
}

/// Scene::virtual method's callees over redemption scene (see the module's notes).
struct SceneSegment<'a> {
    scene: &'a Scene,
    rooms: &'a tsl_walkmesh::Area,
    /// The root instances the record's ignore list holds.
    ignore: Vec<usize>,
}

impl SegmentHost for SceneSegment<'_> {
    fn clear_output(&mut self, info: &mut HitInfo) {
        info.clear_output();
    }
    fn room_count(&self) -> i32 {
        self.rooms.rooms.len() as i32
    }
    fn room(&self, i: i32) -> u32 {
        i as u32
    }
    fn bsp_hit(&mut self, _bsp: u32, _from: V3, _to: V3, _point: &mut V3, _info: &HitInfo) -> bool {
        false
    }
    fn room_box(&mut self, room: u32, from: V3, to: V3) -> bool {
        let Some(mesh) = self.rooms.room_mesh(room as usize) else { return false };
        let Some(root) = mesh.mesh.aabbs.get(mesh.mesh.aabb_root as usize) else { return false };
        tsl_render::aur_math::box_intersect(from, to, root.min, root.max)
    }
    fn room_hit(&mut self, room: u32, from: V3, to: V3, point: &mut V3, _info: &HitInfo) -> bool {
        let Some(mesh) = self.rooms.room_mesh(room as usize) else { return false };
        match mesh.any_hit(from, to) {
            Ok(Some(h)) => {
                *point = h.point;
                true
            }
            _ => false,
        }
    }
    fn gobs_hit(&mut self, from: V3, to: V3, point: &mut V3, info: &mut HitInfo) -> u32 {
        let (a, mut end) = (Vec3::from(from), Vec3::from(to));
        let mut answer = 0;
        for (i, inst) in self.scene.instances.iter().enumerate() {
            if inst.hidden
                || inst.chunk_of.is_some()
                || inst.placed.kind == tsl_render::area::ObjectKind::Room
                || tsl_render::pick::is_room_shell_placeable(inst)
            {
                continue;
            }
            let root = tsl_render::pick::root_instance(self.scene, i);
            if self.ignore.contains(&root) || !tsl_render::hit_check::gob_tested(Some(tsl_render::gobhits::class_word(&inst.model)), inst.hidden, info) {
                continue;
            }
            if let Some(p) = self.scene.instance_ray(i, a, end) {
                end = p;
                answer = root as u32 + 1;
            }
        }
        if answer != 0 {
            *point = end.to_array();
        }
        answer
    }
    fn hold_gob(&mut self, _info: &mut HitInfo, _gob: u32) {}
}

/// from `looker` to `target` over the simulation and the scene: whether it sees it.
pub fn sees(sim: &PlaySim, scene: Option<&Scene>, rooms: &tsl_walkmesh::Area, looker: (u32, Vec3), target: u32) -> bool {
    let mut host = SimSight { sim, scene, rooms, player: Some(looker), flag_622c: 0 };
    let mut record = SightRecord::default();
    tsl_render::sight::line_of_sight(&mut host, looker.0, target, &mut record)
}
