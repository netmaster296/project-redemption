//! tsl-ai's `Targets` over `RulesView`: the search reads the view's creatures
//! live (positions, hit points, death, the party flag), so a creature the round has just
//! killed is no longer a target; what tsl-world doesn't hold - the area's object list, the
//! searcher's visible list, the creatures' personal spaces, reputations, a line of sight -
//! the simulation supplies in `AiSenses` for one searcher. Without it (`RulesView::ai` None)
//! the combat code's search answers no target, as before.

use std::collections::HashMap;

use tsl_ai::talent::CastProperty;
use tsl_ai::target::{Listed, Targets};
use tsl_rules::{Answer, Creatures, Left};

use crate::ObjectId;
use crate::rules_view::RulesView;

/// A line of sight between two points (CSWSArea::ClearLineOfSight's answer): None where it
/// can't be worked out.
pub type LineOfSight<'a> = Box<dyn Fn([f32; 3], [f32; 3]) -> Option<bool> + 'a>;

/// What the simulation knows for one searcher's target search.
pub struct AiSenses<'a> {
    /// The creature whose search this is: `seen` is its visible list.
    pub searcher: u32,
    /// The area's object list in its order (sorted by x).
    pub list: Vec<u32>,
    /// The positions of the list's objects that aren't creatures of the view.
    pub objects: HashMap<u32, [f32; 3]>,
    /// The ids the searcher's visible list has seen.
    pub seen: Vec<u32>,
    /// The creatures' personal spaces (CREPERSPACE).
    pub personal_spaces: HashMap<u32, f32>,
    pub line_of_sight: LineOfSight<'a>,
}

impl RulesView<'_> {
    fn senses(&self) -> Answer<&AiSenses<'_>> {
        self.ai.as_ref().ok_or(Left)
    }

    /// Whether the id names something of the area (a creature of the view or another listed
    /// object).
    fn known(&self, id: u32) -> bool {
        self.creature(ObjectId(id)).is_some() || self.ai.as_ref().is_some_and(|a| a.objects.contains_key(&id))
    }
}

impl Targets for RulesView<'_> {
    type Creature = ObjectId;

    fn creature_id(&self, c: ObjectId) -> u32 {
        c.0
    }

    fn position(&self, c: ObjectId) -> [f32; 3] {
        Creatures::position(self, c)
    }

    fn creature_by_id(&self, id: u32) -> Answer<Option<ObjectId>> {
        Ok(self.creature(ObjectId(id)).map(|c| c.object.id))
    }

    fn area_list(&self, c: ObjectId) -> Answer<Option<Vec<u32>>> {
        let a = self.senses()?;
        Ok(a.list.contains(&c.0).then(|| a.list.clone()))
    }

    fn listed(&self, id: u32) -> Answer<Option<Listed<ObjectId>>> {
        if let Some(c) = self.creature(ObjectId(id)) {
            let c = c.object.id;
            return Ok(Some(Listed { object: Some(Creatures::position(self, c)), creature: Some(c) }));
        }
        Ok(self.senses()?.objects.get(&id).map(|&at| Listed { object: Some(at), creature: None }))
    }

    /// The reputations the simulation filled in (`reputations`, (of, toward, value)); an
    /// object that isn't there has none (50 to GetAIStateReputation).
    fn reputation(&self, of: u32, toward: u32) -> Answer<Option<i32>> {
        if !self.known(of) {
            return Ok(None);
        }
        self.reputations.iter().find(|r| r.0 == of && r.1 == toward).map(|r| Some(r.2)).ok_or(Left)
    }

    fn dead(&self, c: ObjectId) -> Answer<bool> {
        Creatures::dead(self, c)
    }

    fn party_member(&self, c: ObjectId) -> Answer<bool> {
        Ok(Creatures::party_member(self, c) != 0)
    }

    fn current_hit_points(&self, c: ObjectId) -> Answer<i16> {
        Creatures::current_hit_points(self, c)
    }

    fn seen(&self, c: ObjectId, id: u32) -> Answer<bool> {
        let a = self.senses()?;
        if a.searcher != c.0 {
            return Err(Left);
        }
        Ok(a.seen.contains(&id))
    }

    fn personal_space(&self, c: ObjectId) -> Answer<f32> {
        self.senses()?.personal_spaces.get(&c.0).copied().ok_or(Left)
    }

    fn line_of_sight(&self, _c: ObjectId, from: [f32; 3], to: [f32; 3], _target: u32) -> Answer<bool> {
        (self.senses()?.line_of_sight)(from, to).ok_or(Left)
    }
}

/// tsl-ai's talent choice over the view: the tables' categories and ranks (spells.2da's and
/// feat.2da's Category and MaxCR), the exclusion cells, and the creature's talent flags (the
/// effects' AI state mask, CSWSCreature ).
impl tsl_ai::talent::TalentFacts for RulesView<'_> {
    fn talent_flags(&self, c: ObjectId) -> u16 {
        self.c(c).effect_fields.ai_state
    }

    fn in_area(&self, c: ObjectId) -> Answer<bool> {
        Ok(self.c(c).object.area != crate::object::INVALID)
    }

    fn spell_category(&self, spell: i32) -> i32 {
        self.tables.spells.get(spell as usize).map_or(0, |s| s.category)
    }

    fn spell_rank(&self, spell: i32) -> i32 {
        self.tables.spells.get(spell as usize).map_or(0, |s| s.max_cr)
    }

    fn feat_category(&self, feat: u16) -> i32 {
        self.tables.feats.get(feat as usize).map_or(0, |f| f.category)
    }

    fn feat_rank(&self, feat: u16) -> i32 {
        self.tables.feats.get(feat as usize).map_or(0, |f| f.max_cr)
    }

    /// : the talent's row of spells.2da (kind 0) or feat.2da (kind 1) has an
    /// Exclusion cell that is found and not 0 (the inclusion argument changes nothing); any
    /// other kind is included.
    fn talent_included(&self, _s: ObjectId, kind: i32, id: i32, _inclusion: i32) -> Answer<bool> {
        let row = usize::try_from(id).ok();
        let excluded = match kind {
            0 => row.and_then(|r| self.tables.spells.get(r)).is_some_and(|s| s.excluded),
            1 => row.and_then(|r| self.tables.feats.get(r)).is_some_and(|f| f.excluded),
            _ => false,
        };
        Ok(!excluded)
    }

    /// The view's lists are vectors: always readable.
    fn lists_readable(&self, _s: ObjectId) -> Answer<()> {
        Ok(())
    }

    /// The cast-spell properties of the equipped items: the slots 0-19 (the last item put in a
    /// slot is the one there), each item's active list.
    fn equipped_casts(&self, c: ObjectId) -> Answer<Vec<CastProperty>> {
        let creature = self.c(c);
        let mut out = Vec::new();
        for slot in 0..20u32 {
            if let Some((_, item)) = creature.equipment.iter().rev().find(|(bit, _)| *bit == 1 << slot)
                && item.flags & crate::item::flags::DELETING == 0
            {
                casts_of(item, |p| p.useable != 0, &mut out);
            }
        }
        Ok(out)
    }

    /// The cast-spell properties of the inventory's items that can't be equipped (the party's
    /// items for a party member: `RulesServer::party_item_casts`, Left when the simulation
    /// didn't give them).
    fn repository_casts(&self, c: ObjectId) -> Answer<Vec<CastProperty>> {
        let creature = self.c(c);
        if creature.party_member != 0 {
            return self.server.party_item_casts.clone().ok_or(Left);
        }
        repository_casts_of(&creature.inventory, self.tables).ok_or(Left)
    }
}

/// An item's active cast-spell properties (type 10) that pass `useable` and the upgrade slot
/// they need (none, or filled), appended in list order.
fn casts_of(item: &crate::item::Item, useable: impl Fn(&crate::properties::ItemProperty) -> bool, out: &mut Vec<CastProperty>) {
    for (i, p) in item.properties[0].iter().enumerate() {
        let gate = p.upgrade_type == 0xff || (1u32 << (p.upgrade_type & 0x1f)) & item.upgrades != 0;
        if p.kind == PROPERTY_CAST_SPELL && gate && useable(p) {
            out.push(CastProperty { spell: p.subtype, item: item.object.id.0, property: i as i32 });
        }
    }
}

/// The property list's cast-spell type (ITEM_PROPERTY_CAST_SPELL).
const PROPERTY_CAST_SPELL: u16 = 10;

/// The cast-spell properties of a repository's items:
/// the items whose base item has no equipable slots, a property useable or the item charged.
/// None for an item whose base item the table doesn't have (the game reads through a null).
pub fn repository_casts_of(items: &[crate::item::Item], tables: &crate::tables::RuleTables) -> Option<Vec<CastProperty>> {
    let mut out = Vec::new();
    for item in items {
        if item.flags & crate::item::flags::DELETING != 0 {
            continue;
        }
        let base = tables.base_items.get(item.base_item as usize)?;
        if base.equipable_slots == 0 {
            casts_of(item, |p| p.useable != 0 || item.charges > 0, &mut out);
        }
    }
    Some(out)
}

/// GetCreatureTalentBest / GetCreatureTalentRandom's picker over the view (tsl-ai's
/// `talent::pick_talent`): the talent (kind, id; -1, -1 for none) and rand's seed after.
/// Left where the game would go on to something not standalone (the items' cast-spell properties, a
/// skill talent).
pub fn pick_talent(view: &RulesView<'_>, creature: ObjectId, request: tsl_ai::talent::Request, seed: u32) -> Answer<tsl_ai::talent::Picked> {
    tsl_ai::talent::pick_talent(view, creature, &request, seed)
}

/// GetCreatureHasTalent's HasTalent on a creature's stats.
pub fn has_talent(view: &RulesView<'_>, creature: ObjectId, kind: i32, id: i32) -> Answer<bool> {
    tsl_ai::talent::has_talent(view, creature, kind, id)
}

pub use tsl_ai::talent::Request as TalentRequest;
pub use tsl_ai::talent::Picked as PickedTalent;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::{flags, Item};
    use crate::properties::ItemProperty;
    use crate::tables::{BaseItemDef, RuleTables};

    #[test]
    fn deleting_items_are_excluded_from_ai_repository_casts() {
        let mut tables = RuleTables::load(|_| None);
        tables.base_items.push(BaseItemDef::default());
        let mut live = Item::new(ObjectId(0x100));
        live.base_item = 0;
        live.charges = 1;
        live.properties[0].push(ItemProperty { kind: PROPERTY_CAST_SPELL, subtype: 186, cost_value: 1, useable: 1, upgrade_type: 0xff, ..Default::default() });
        let mut spent = live.clone();
        spent.object.id = ObjectId(0x101);
        spent.flags |= flags::DELETING;
        spent.properties[0][0].useable = 0;

        let casts = repository_casts_of(&[live, spent], &tables).expect("casts");
        assert_eq!(casts.len(), 1, "spent item flagged DELETING must not be offered to AI even when charges > 0");
        assert_eq!(casts[0].item, 0x100);
    }
}
