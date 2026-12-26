//! tsl-world's creature_ops lifts run on the simulation (the package srv-cre-creature-area):
//! AddToArea for the creatures it places from outside the area (CreateObject's creature case
//! with `(area, x, y, z, 1, 1)`, an encounter's spawn with `(.., 0, 0)`), and AddGold and its
//! two siblings for the item world (`SimItems`' add_gold, add_components, add_chemicals), over
//! [`SimArea`] and [`SimCounters`].
//!
//! What the simulation has no model of is a no-op counted in `unmodelled` (the client's area
//! message of a player's creature entering another area, an area of effect following a creature
//! a visual effect the rules view can't build); the CC messages the standalone flow send are built with
//! tsl-net's writer (`cc::build`) and kept in `Server::client_cc` until a viewer takes them.
//!
//! Not wired: the module's own leaving (lifecycle.rs: keeps the module's state
//! before UnloadModule's RemoveFromArea(0), so the perception events it would queue belong to a
//! module that is going away, and the game clears its queue right after), and the GIT's
//! creatures (LoadCreatures' AddToArea(.., reload, 0) through `Server::load_area`).

use tsl_net::cc::{self, Cc, CcData, CcWorld};
use tsl_world::creature_ops::{Answer, EffectView, INVALID, Left, Message, NewEffect, area, gold};
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::events::{ScriptEvent, script_event};
use crate::script::{Observer, Runner};

/// The player id the simulation's single client has (the CSWSPlayer's +4 the CC messages are
/// addressed to).
pub const PLAYER_ID: u32 = 1;

struct Quiet;

impl Observer for Quiet {}

/// tsl-net's writer's world: no combat debug log; the item names kind 8 asks aren't asked here.
struct NoNames;

impl CcWorld for NoNames {
    fn combat_debug_log(&self) -> u32 {
        0
    }
    fn item_name(&self, _id: u32) -> Option<tsl_net::loc::LocWire> {
        None
    }
}

/// A CSWCCMessageData as tsl-net's writer reads it.
pub fn cc_data(m: &Message) -> CcData {
    CcData { ints: m.ints.iter().map(|&v| v as i32).collect(), floats: m.floats.clone(), strings: Vec::new(), objects: m.objects.clone() }
}

/// SendServerToPlayerCCMessage(player, kind, data, 0) as the simulation keeps it: the frame
/// tsl-net's writer builds (a stale or empty send is kept as nothing).
fn send_cc(runner: &mut Runner, player: u32, kind: u8, data: &Message) {
    if let Cc::Send(frame) = cc::build(kind, Some(&cc_data(data)), &NoNames) {
        runner.server.client_cc.push((player, kind, frame));
    }
}

/// The creature the player's client controls (GetClientObjectByObjectId answers only for it).
///
/// CServerExoAppInternal::GetClientObjectByObjectId walks the server's players (one in
/// the simulation) and answers the CSWSPlayer whose game object (CSWSPlayer::GetGameObject, the
/// creature the player controls: the party's leader after SetLeader's SetGameObject) has
/// the id; OBJECT_INVALID (0x7f000000) never matches. A party member that is not the leader has no
/// client object, so its own OnBlocked runs; the
/// leader's does not.
pub fn has_client(runner: &Runner, id: u32) -> bool {
    id != INVALID && runner.server.party.controlled_creature() == id
}

/// The creature functions of one creature over the simulation's server.
pub struct SimArea<'r> {
    pub runner: &'r mut Runner,
    pub id: u32,
    /// The calls answered as no-ops because the simulation has no model of them, in order.
    pub unmodelled: Vec<&'static str>,
}

impl<'r> SimArea<'r> {
    pub fn new(runner: &'r mut Runner, id: u32) -> SimArea<'r> {
        SimArea { runner, id, unmodelled: Vec::new() }
    }

    fn header_id(&self) -> u32 {
        self.runner.server.area.as_ref().map_or(INVALID, |a| a.header.id.0)
    }

    fn creature(&self) -> Option<&tsl_world::Creature> {
        self.runner.server.area.as_ref()?.creature(ObjectId(self.id)).map(|c| &c.data)
    }

    fn creature_mut(&mut self) -> Option<&mut tsl_world::Creature> {
        match self.runner.server.area.as_mut()?.objects.get_mut(&ObjectId(self.id))? {
            Thing::Creature(c) => Some(&mut c.data),
            _ => None,
        }
    }

    /// A field the simulation keeps nowhere else.
    fn field(&self, offset: u16) -> Option<u32> {
        self.runner.server.state(self.id)?.handler_fields.get(&(offset, 4)).copied()
    }

    fn set_field(&mut self, offset: u16, value: u32) {
        self.runner.server.state_mut(self.id).handler_fields.insert((offset, 4), value);
    }
}

impl area::AreaLife for SimArea<'_> {
    fn has_client(&mut self) -> Answer<bool> {
        Ok(has_client(self.runner, self.id))
    }
    /// The area handle is the area's object id: the creature is in it when it is in the area's
    /// list with the area as its own.
    fn area(&mut self) -> Answer<u32> {
        let header = self.header_id();
        let Some(area) = self.runner.server.area.as_ref() else { return Ok(0) };
        let placed = area.list.contains(&ObjectId(self.id)) && self.creature().is_some_and(|c| c.object.area.0 == header);
        Ok(if placed { header } else { 0 })
    }
    fn area_object_id(&mut self, area: u32) -> Answer<u32> {
        Ok(area)
    }
    /// : one player while the party is there (create.rs's test before this lift).
    fn area_players(&mut self, _area: u32) -> Answer<i32> {
        Ok((!self.runner.server.party.creatures.is_empty()) as i32)
    }
    fn has_ai_master(&mut self) -> Answer<bool> {
        Ok(true)
    }
    /// : the areas of effect linked to the creature, by id.
    fn aoe_ids(&mut self) -> Answer<Vec<u32>> {
        let Some(area) = self.runner.server.area.as_ref() else { return Ok(Vec::new()) };
        let mut ids: Vec<u32> = area
            .objects
            .values()
            .filter_map(|t| match t {
                Thing::AreaOfEffect(a) if a.linked_to_object == self.id => Some(a.object.id.0),
                _ => None,
            })
            .collect();
        ids.sort_unstable();
        Ok(ids)
    }
    fn is_aoe(&mut self, id: u32) -> Answer<bool> {
        Ok(matches!(self.runner.server.area.as_ref().and_then(|a| a.get(ObjectId(id))), Some(Thing::AreaOfEffect(_))))
    }
    fn aoe_add_to_area(&mut self, _id: u32, _area: u32, _at: [f32; 3]) -> Answer<()> {
        self.unmodelled.push("an area of effect following its creature into an area");
        Ok(())
    }
    fn aoe_remove_from_area(&mut self, id: u32) -> Answer<()> {
        self.runner.aoe_remove_from_area(id, &mut Quiet);
        Ok(())
    }
    fn module_name(&mut self) -> Answer<Vec<u8>> {
        Ok(self.runner.server.module.name.as_bytes().to_vec())
    }
    fn race(&mut self) -> Answer<u16> {
        self.creature().map(|c| c.stats.race).ok_or(Left("the creature isn't in the area"))
    }
    fn effects(&mut self) -> Answer<Vec<EffectView>> {
        let c = self.creature().ok_or(Left("the creature isn't in the area"))?;
        Ok(c.effects.iter().map(|e| EffectView { id: e.id, kind: e.kind, subtype: e.subtype, creator: e.creator, int0: e.int(0) }).collect())
    }
    fn remove_effect_by_id(&mut self, id: u64) -> Answer<()> {
        let me = self.id;
        if self.runner.creature_of(me).is_none() {
            return Ok(());
        }
        let removed = crate::combat::with_view(self.runner, &mut Quiet, |v| tsl_rules::effect_list::remove_effect_by_id(v, ObjectId(me), id).map(|_| ()));
        if !matches!(removed, Some(Ok(()))) {
            self.unmodelled.push("RemoveEffectById the rules view couldn't answer");
        }
        Ok(())
    }
    fn apply_effect(&mut self, effect: NewEffect) -> Answer<()> {
        let me = self.id;
        if self.runner.creature_of(me).is_none() {
            return Ok(());
        }
        let applied = crate::combat::with_view(self.runner, &mut Quiet, |v| -> tsl_rules::Answer<()> {
            let built = v.build_effect(effect)?;
            let handle = v.add_loose(built);
            tsl_rules::effect_list::apply_effect(v, ObjectId(me), handle, 0, 0)
        });
        if !matches!(applied, Some(Ok(()))) {
            self.unmodelled.push("an effect the rules view couldn't apply");
        }
        Ok(())
    }
    fn last_area_id(&mut self) -> Answer<u32> {
        Ok(self.field(0x350).unwrap_or(INVALID))
    }
    fn set_last_place(&mut self, area_id: u32, at: [f32; 3]) -> Answer<()> {
        self.set_field(0x350, area_id);
        for (i, v) in at.iter().enumerate() {
            self.set_field(0x354 + 4 * i as u16, v.to_bits());
        }
        self.set_field(0x360, 0);
        Ok(())
    }
    fn has_message(&mut self) -> Answer<bool> {
        Ok(true)
    }
    fn send_client_area(&mut self, _area: u32, _at: [f32; 3]) -> Answer<()> {
        self.unmodelled.push("SendServerToPlayerArea_ClientArea (the simulation's transitions move the player)");
        Ok(())
    }
    fn set_area(&mut self, area: u32) -> Answer<()> {
        let header = self.header_id();
        if let Some(c) = self.creature_mut() {
            c.object.area = if area == 0 { tsl_world::INVALID } else { ObjectId(header) };
        }
        Ok(())
    }
    /// SetPosition(v, a, update, quiet): in the area's list, the area's SetPosition (the list put
    /// back in order with `update`); out of it, the object's own.
    fn set_position(&mut self, at: [f32; 3], _a: u32, b: u32, c: u32) -> Answer<()> {
        let id = ObjectId(self.id);
        let bits = at.map(f32::to_bits);
        if let Some(area) = self.runner.server.area.as_mut() {
            if area.list.contains(&id) && c == 0 {
                area.set_position(id, bits, b != 0);
            } else if let Some(Thing::Creature(cr)) = area.objects.get_mut(&id) {
                cr.data.object.set_position(bits, c != 0);
            }
        }
        Ok(())
    }
    fn area_add_object(&mut self, _area: u32, _flag: u32) -> Answer<()> {
        if let Some(area) = self.runner.server.area.as_mut() {
            area.add_to_list(ObjectId(self.id));
        }
        Ok(())
    }
    fn area_remove_object(&mut self, _area: u32) -> Answer<()> {
        if let Some(area) = self.runner.server.area.as_mut() {
            area.list.retain(|o| o.0 != self.id);
        }
        Ok(())
    }
    fn ai_level(&mut self) -> Answer<u32> {
        Ok(self.runner.server.ai.levels.get(&self.id).copied().unwrap_or(0) as u32)
    }
    fn set_ai_level(&mut self, level: u32) -> Answer<()> {
        self.runner.server.ai.set_level(self.id, level as usize);
        Ok(())
    }
    fn load_from_save(&mut self) -> Answer<bool> {
        Ok(self.runner.server.load_from_save)
    }
    fn update_subareas(&mut self, area_id: u32, events: u32) -> Answer<()> {
        if area_id == INVALID {
            self.unmodelled.push("the subareas of no area");
            return Ok(());
        }
        let at = self.creature().map_or([0.0; 3], |c| c.object.position());
        self.runner.update_subareas_on_jump(self.id, at, events != 0);
        Ok(())
    }
    fn clear_visible_list(&mut self) -> Answer<()> {
        self.runner.server.state_mut(self.id).perception.visible.clear();
        Ok(())
    }
    /// : the area's creatures in the list's order.
    fn area_creatures(&mut self, _area: u32) -> Answer<Vec<u32>> {
        let Some(area) = self.runner.server.area.as_ref() else { return Ok(Vec::new()) };
        Ok(area.list.iter().filter(|id| area.creature(**id).is_some()).map(|id| id.0).collect())
    }
    fn creature_exists(&mut self, id: u32) -> Answer<bool> {
        Ok(self.runner.server.area.as_ref().is_some_and(|a| a.creature(ObjectId(id)).is_some()))
    }
    fn visible_flags(&mut self, of: u32) -> Answer<Option<u8>> {
        Ok(self.runner.server.state(of).and_then(|s| s.perception.visible.iter().find(|e| e.id == self.id)).map(|e| e.flags))
    }
    fn perception_event(&mut self, to: u32, kind: i32) -> Answer<()> {
        let me = self.id;
        let event = ScriptEvent { integers: vec![kind], objects: vec![me], ..ScriptEvent::new(script_event::PERCEPTION) };
        self.runner.signal(me, to, event);
        Ok(())
    }
    fn remove_from_visible_list(&mut self, of: u32) -> Answer<()> {
        let me = self.id;
        self.runner.server.state_mut(of).perception.visible.retain(|e| e.id != me);
        Ok(())
    }
}

/// A creature made outside the area (CreateObject's creature case, an encounter's spawn) put
/// into it: registered as its constructor and loader leave it (the module's tags, its state
/// AI level 0, the object table) but in no area yet, then AddToArea(area, at, reload, subareas)
/// standalone. The calls the simulation has no model of, for the caller to note.
pub fn place_new(runner: &mut Runner, c: tsl_world::Creature, at: [f32; 3], reload: u32, subareas: u32) -> Vec<&'static str> {
    place_new_with(runner, c, at, reload, subareas, |_, _| {})
}

/// `place_new` with `before` run on the registered creature before AddToArea (CreateObject's
/// appear effect, which the engine applies to the creature it made before adding it).
pub fn place_new_with(runner: &mut Runner, c: tsl_world::Creature, at: [f32; 3], reload: u32, subareas: u32, before: impl FnOnce(&mut Runner, u32)) -> Vec<&'static str> {
    let id = c.object.id.0;
    let has_area = runner.server.area.is_some();
    runner.server.register_creature(c, None);
    let Some(header) = runner.server.area.as_ref().map(|a| a.header.id.0) else { return Vec::new() };
    if let Some(area) = runner.server.area.as_mut() {
        // register_creature put it in the list with the area; a new creature has none yet.
        area.list.retain(|o| o.0 != id);
        if let Some(Thing::Creature(cr)) = area.objects.get_mut(&ObjectId(id)) {
            cr.data.object.area = tsl_world::INVALID;
        }
    }
    before(runner, id);
    let mut s = SimArea::new(runner, id);
    if has_area && let Err(Left(why)) = area::add_to_area(&mut s, id, header, at, reload, subareas) {
        s.unmodelled.push(why);
    }
    s.unmodelled
}

/// CSWSCreature::RemoveFromArea(quiet) standalone on a creature of the area.
pub fn remove(runner: &mut Runner, id: u32, quiet: u32) -> Vec<&'static str> {
    let mut s = SimArea::new(runner, id);
    if let Err(Left(why)) = area::remove_from_area(&mut s, quiet) {
        s.unmodelled.push(why);
    }
    s.unmodelled
}

/// The counters of one creature over the simulation: GetGold and SetGold as the item world has
/// them (a party member's are the party table's), the components and chemicals likewise.
pub struct SimCounters<'r> {
    pub runner: &'r mut Runner,
    pub id: u32,
}

impl SimCounters<'_> {
    fn table(&mut self) -> Answer<&mut tsl_formats::save::PartyTable> {
        self.runner.server.party.table.as_mut().ok_or(Left("no party table"))
    }

    fn creature_mut(&mut self) -> Answer<&mut tsl_world::Creature> {
        match self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(self.id))) {
            Some(Thing::Creature(c)) => Ok(&mut c.data),
            _ => Err(Left("the creature isn't in the area")),
        }
    }
}

impl gold::Counters for SimCounters<'_> {
    fn id(&mut self) -> Answer<u32> {
        Ok(self.id)
    }
    fn gold(&mut self) -> Answer<i32> {
        if self.runner.party_member(self.id) {
            return Ok(self.table()?.credits as i32);
        }
        Ok(self.creature_mut()?.gold as i32)
    }
    fn set_gold(&mut self, amount: i32) -> Answer<()> {
        let amount = amount.min(gold::COUNTER_MAX);
        if self.runner.party_member(self.id) {
            self.table()?.credits = i64::from(amount);
        } else {
            self.creature_mut()?.gold = amount as u32;
        }
        Ok(())
    }
    fn in_party(&mut self) -> Answer<u32> {
        Ok(self.runner.party_member(self.id) as u32)
    }
    fn own(&mut self, c: gold::Counter) -> Answer<i32> {
        let cr = self.creature_mut()?;
        Ok(match c {
            gold::Counter::Components => cr.item_component,
            gold::Counter::Chemicals => cr.chemicals,
        } as i32)
    }
    fn set_own(&mut self, c: gold::Counter, value: i32) -> Answer<()> {
        let cr = self.creature_mut()?;
        match c {
            gold::Counter::Components => cr.item_component = value as u32,
            gold::Counter::Chemicals => cr.chemicals = value as u32,
        }
        Ok(())
    }
    fn party(&mut self, c: gold::Counter) -> Answer<i32> {
        let t = self.table()?;
        Ok(match c {
            gold::Counter::Components => t.components,
            gold::Counter::Chemicals => t.chemicals,
        } as i32)
    }
    fn set_party(&mut self, c: gold::Counter, value: i32) -> Answer<()> {
        let t = self.table()?;
        match c {
            gold::Counter::Components => t.components = i64::from(value),
            gold::Counter::Chemicals => t.chemicals = i64::from(value),
        }
        Ok(())
    }
    fn client_player_id(&mut self) -> Answer<Option<u32>> {
        Ok(has_client(self.runner, self.id).then_some(PLAYER_ID))
    }
    fn send_cc(&mut self, player_id: u32, kind: u8, data: &Message) -> Answer<()> {
        send_cc(self.runner, player_id, kind, data);
        Ok(())
    }
    fn new_item(&mut self, _template: &[u8]) -> Answer<u32> {
        Err(Left("TransferGold's credits item"))
    }
    fn set_stack_size(&mut self, _item: u32, _size: u32) -> Answer<()> {
        Err(Left("TransferGold's credits item"))
    }
    fn set_possessor(&mut self, _item: u32, _possessor: u32) -> Answer<()> {
        Err(Left("TransferGold's credits item"))
    }
    fn add_drop_item_actions(&mut self, _item: u32, _location: u32) -> Answer<()> {
        Err(Left("TransferGold's credits item"))
    }
    fn target(&mut self, _target: u32) -> Answer<gold::Target> {
        Err(Left("TransferGold's target"))
    }
    fn add_to_repository(&mut self, _item: u32) -> Answer<()> {
        Err(Left("TransferGold's credits item"))
    }
    fn add_give_item_actions(&mut self, _item: u32, _target: u32) -> Answer<()> {
        Err(Left("TransferGold's credits item"))
    }
    fn delete_item(&mut self, _item: u32) -> Answer<()> {
        Err(Left("TransferGold's credits item"))
    }
}

/// AddGold(amount, 1), (components) or (amount, 1) (chemicals) on `creature`, as the item world asks them.
pub fn add_counter(runner: &mut Runner, creature: u32, counter: Option<gold::Counter>, amount: i32) -> Answer<()> {
    add_counter_with_notice(runner, creature, counter, amount, true)
}

/// Same as [`add_counter`], with explicit control over whether party credit gains queue the
/// modal Status Summary credits popup (`false` for loot drops/containers, `true` for quest/script rewards).
pub fn add_counter_with_notice(
    runner: &mut Runner,
    creature: u32,
    counter: Option<gold::Counter>,
    amount: i32,
    notify_summary: bool,
) -> Answer<()> {
    let is_party = runner.party_member(creature);
    let mut c = SimCounters { runner, id: creature };
    let res = match counter {
        None => gold::add_gold(&mut c, amount, 1),
        Some(k) => gold::add_counter(&mut c, k, amount, 1),
    };
    // Queue Status Summary credits notice (`event::CREDITS = 1`) for scripted/dialogue party gold
    // rewards like `a_givecredits`, while keeping container/corpse loot drops popup-free.
    if notify_summary && res.is_ok() && counter.is_none() && is_party && amount != 0 {
        runner.server.summary_events.push((1, amount as u32));
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_feedback_frame_is_tsl_nets_kind_0xb() {
        // SendFeedbackMessage(0x94, {integer 0 = 25}) as the writer lays it out: major 0x12,
        // minor 0xb, the sub-kind WORD first.
        let data = Message::new(0).int(0, 25).int(9, 0x94);
        let Cc::Send(frame) = cc::build(0xb, Some(&cc_data(&data)), &NoNames) else { panic!("no frame") };
        assert_eq!(&frame[..3], &[b'P', 0x12, 0xb]);
    }

    #[test]
    fn loot_credits_do_not_queue_status_summary_popup_while_script_rewards_do() {
        let mut s = crate::server::Server::blank_for_test();
        let pc = 0x10u32;
        s.party.creatures.push(pc);
        let table = tsl_formats::save::PartyTable {
            pc_name: String::new(),
            credits: 100,
            components: 0,
            chemicals: 0,
            swoop_times: [0; 3],
            xp_pool: 0,
            seconds_played: 0,
            controlled_npc: -1,
            solo_mode: false,
            cheat_used: 0,
            members: Vec::new(),
            puppets: Vec::new(),
            npcs: Vec::new(),
            puppets_available: Vec::new(),
            influence: Vec::new(),
            ai_state: 0,
            follow_state: 0,
            galaxy_map: None,
            pazaak_cards: Vec::new(),
            pazaak_side_deck: Vec::new(),
            tutorials_shown: Vec::new(),
            last_gui_panel: 0,
            cost_multipliers: Vec::new(),
            journal_sort_order: 0,
            journal: Vec::new(),
            feedback_log: Vec::new(),
            dialogue_log: Vec::new(),
            combat_log: Vec::new(),
        };
        s.party.table = Some(table);
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        let mut c = tsl_world::Creature::new(ObjectId(pc));
        c.party_member = 1;
        area.objects.insert(
            ObjectId(pc),
            crate::area::Thing::Creature(Box::new(crate::area::Creature {
                data: c,
                pathfind: tsl_walkmesh::Walker::new(pc, 0.4, 0.4, 1.8),
            })),
        );
        area.list.push(ObjectId(pc));
        s.area = Some(area);
        let mut runner = Runner::new(
            s,
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );

        // 1. Looting credits from a container/drop (`notify_summary = false`): adds gold, ZERO popup.
        add_counter_with_notice(&mut runner, pc, None, 75, false).expect("silent loot credits");
        assert_eq!(runner.server.party.table.as_ref().unwrap().credits, 175);
        assert!(runner.server.summary_events.is_empty(), "loot credits must NOT emit Status Summary popup");

        // 2. Quest/dialogue reward (`add_counter` -> `notify_summary = true`): adds gold AND emits popup.
        add_counter(&mut runner, pc, None, 250).expect("quest reward credits");
        assert_eq!(runner.server.party.table.as_ref().unwrap().credits, 425);
        assert_eq!(runner.server.summary_events, vec![(1, 250)]);
    }
}
