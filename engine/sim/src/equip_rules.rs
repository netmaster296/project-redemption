//! tsl-items' `EquipRules` over the simulation: CanEquipItem's creature, item and base item
//! facts read from tsl-world's creatures and items and the rule
//! tables, so `SimItems::can_equip_item` and the equipment screen's red entries run the standalone
//! rules of.
//!
//! Differences from the game's reads (all of them decline, `Left`, rather than guess): the
//! gender limitation compares the low byte of an address (the game's bug: GetFirstName where
//! GetGender was meant), which isn't a value the simulation has.

use tsl_items::can_equip::{EquipBase, EquipRules};
use tsl_items::{Answer, Left};
use tsl_world::{Creature, Item, ObjectId};

use crate::host::find_item;
use crate::server::Server;

/// The server's creatures and items as CanEquipItem reads them; `sent` collects the feedback
/// messages (creature, message) the check would send.
pub struct SimEquip<'a> {
    pub server: &'a Server,
    pub sent: Vec<(u32, u32)>,
    /// The creatures' current and maximum hit points, for the rules that ask (`can_use_item`):
    /// the maximum is tsl-rules' work (a combat view), so the caller gives it.
    pub hit_points: Vec<(u32, i16, i16)>,
}

impl<'a> SimEquip<'a> {
    pub fn new(server: &'a Server) -> SimEquip<'a> {
        SimEquip { server, sent: Vec::new(), hit_points: Vec::new() }
    }

    fn creature(&self, id: u32) -> Answer<&'a Creature> {
        match self.server.area.as_ref().and_then(|a| a.creature(ObjectId(id))) {
            Some(c) => Ok(&c.data),
            None => Err(Left),
        }
    }

    fn item(&self, id: u32) -> Option<&'a Item> {
        find_item(self.server, id)
    }

    fn tables(&self) -> Answer<&'a tsl_world::tables::RuleTables> {
        tsl_world::Rules::rule_tables(&self.server.rules).ok_or(Left)
    }

    /// lists: a property counts when it needs no upgrade slot or the slot's
    /// upgrade is fitted.
    fn live(item: &Item, p: &tsl_world::properties::ItemProperty) -> bool {
        p.upgrade_type == 0xff || (1u32.wrapping_shl(p.upgrade_type as u32) & item.upgrades) != 0
    }
}

impl EquipRules for SimEquip<'_> {
    fn has_stats(&self, creature: u32) -> Answer<()> {
        self.creature(creature).map(|_| ())
    }

    fn is_pc(&self, creature: u32) -> Answer<bool> {
        Ok(self.creature(creature)?.stats.is_pc == 1)
    }

    fn level(&self, creature: u32) -> Answer<u8> {
        let rules = &self.creature(creature)?.stats.rules;
        Ok((0..rules.class_count.min(2)).map(|i| rules.classes[i as usize].level as i32).sum::<i32>() as u8)
    }

    fn alignment(&self, creature: u32) -> Answer<i16> {
        Ok(self.creature(creature)?.stats.good_evil as i16)
    }

    fn class_ids(&self, creature: u32) -> Answer<Vec<u16>> {
        let rules = &self.creature(creature)?.stats.rules;
        Ok((0..rules.class_count.min(2)).map(|i| rules.classes[i as usize].class as u16).collect())
    }

    fn race(&self, creature: u32) -> Answer<u16> {
        Ok(self.creature(creature)?.stats.race)
    }

    fn subrace(&self, creature: u32) -> Answer<u8> {
        Ok(self.creature(creature)?.stats.subrace_index)
    }

    /// STR, DEX, CON, INT, WIS, CHA by subtype; the game reads CON for INT. (tsl-world's
    /// scores are in its ABILITIES order: Str, Dex, Int, Wis, Con, Cha.)
    fn base_score(&self, creature: u32, subtype: usize) -> Answer<u8> {
        const AT: [usize; 6] = [0, 1, 4, 4, 3, 5];
        Ok(self.creature(creature)?.stats.abilities[*AT.get(subtype).ok_or(Left)?])
    }

    fn has_feat(&self, creature: u32, feat: u16) -> Answer<bool> {
        Ok(self.creature(creature)?.stats.rules.has_feat(feat))
    }

    fn feat_uses_remaining(&self, creature: u32, feat: u16) -> Answer<u8> {
        let stats = &self.creature(creature)?.stats.rules;
        let Some(def) = self.tables()?.feats.get(feat as usize).filter(|f| f.defined) else { return Ok(0) };
        if !stats.has_feat(feat) {
            return Ok(0);
        }
        Ok(match stats.feat_uses.iter().find(|u| u.feat == feat) {
            None => 100,
            Some(u) => def.uses_per_day.wrapping_sub(u.used).min(100),
        })
    }

    fn gender_byte(&self, creature: u32) -> Answer<u32> {
        Ok(self.creature(creature)?.stats.gender as u32)
    }

    fn creature_tag(&self, creature: u32) -> Answer<Vec<u8>> {
        Ok(self.creature(creature)?.object.tag.clone())
    }

    fn is_players_own(&self, creature: u32) -> bool {
        self.creature(creature).is_ok_and(|c| c.player_created != 0)
    }

    fn iprp_pc_tag(&self, subtype: u16) -> Answer<Vec<u8>> {
        let table = self.tables()?.iprp_pc.as_ref().ok_or(Left)?;
        Ok(table.string_entry(subtype as i32, b"ExpectedTag").0)
    }

    fn attribute_cost(&self, cost: u16) -> Answer<Option<i32>> {
        let table = self.tables()?.combat.cost_tables.get(0x1a).and_then(|t| t.as_ref()).ok_or(Left)?;
        Ok(table.int_entry(cost as i32, b"Value").0)
    }

    fn items_have_levels(&self) -> Answer<bool> {
        // The server info's flag: the module's rule
        // on in the game's default server.
        Ok(true)
    }

    fn item_base_id(&self, item: u32) -> Answer<i32> {
        Ok(self.item(item).ok_or(Left)?.base_item as i32)
    }

    fn base(&self, id: i32) -> Answer<Option<EquipBase>> {
        let def = match usize::try_from(id).ok().and_then(|i| self.tables().ok()?.base_items.get(i)) {
            Some(d) => d,
            None => {
                self.tables()?;
                return Ok(None);
            }
        };
        Ok(Some(EquipBase {
            slots: def.equipable_slots as u32,
            wield: def.wield,
            weapon_type: def.weapon_type,
            ranged: def.ranged,
            weapon_size: def.size,
            item_type: def.item_type,
            required_feats: def.required_feats[..def.required_feat_count as usize].to_vec(),
            droid_or_human: def.droid_or_human,
            deny_subrace: def.deny_subrace,
        }))
    }

    fn item_flags(&self, item: u32) -> u32 {
        self.item(item).map_or(0, |i| i.flags)
    }

    /// CSWSItem::GetMinEquipLevel.
    fn min_equip_level(&self, item: u32) -> Answer<u8> {
        let item = self.item(item).ok_or(Left)?;
        let table = self.tables()?.item_value.as_ref().ok_or(Left)?;
        let multiplier = self.server.party.table.as_ref().and_then(|t| t.cost_multipliers.get(item.base_item as usize)).map_or(1.0, |&m| m);
        let cost = item.cost(multiplier);
        let rows = table.rows();
        let mut row = 0;
        while row < rows {
            let value = table.int_entry(row, b"MAXSINGLEITEMVALUE").0.ok_or(Left)?;
            if cost <= value as u32 {
                break;
            }
            row += 1;
        }
        Ok((row + 1) as u8)
    }

    fn has_property(&self, item: u32, kind: u16, subtype: u16) -> bool {
        let Some(item) = self.item(item) else { return false };
        item.properties.iter().flatten().any(|p| Self::live(item, p) && p.kind == kind && (subtype == 0 || p.subtype == subtype))
    }

    fn passive(&self, item: u32, kind: u16) -> Vec<(u16, u16)> {
        let Some(item) = self.item(item) else { return Vec::new() };
        item.properties[1].iter().filter(|p| Self::live(item, p) && p.kind == kind).map(|p| (p.subtype, p.cost_value)).collect()
    }

    fn slot_item(&self, creature: u32, mask: u32) -> Answer<Option<u32>> {
        let c = self.creature(creature)?;
        if tsl_items::slot::index(mask).is_none() {
            return Ok(None);
        }
        Ok(c.equipment.iter().find(|(m, _)| *m == mask).map(|(_, i)| i.object.id.0))
    }

    fn feedback(&mut self, creature: u32, message: u32) {
        self.sent.push((creature, message));
    }

    fn creature_size(&self, creature: u32) -> Answer<i32> {
        Ok(self.creature(creature)?.creature_size as i32)
    }

    fn hit_points(&self, creature: u32) -> Answer<(i16, i16)> {
        self.hit_points.iter().find(|h| h.0 == creature).map(|h| (h.1, h.2)).ok_or(Left)
    }
}

/// CanEquipItem(item, &slot, 0, 0, 0) for a creature ( as the equipment screen's
/// list asks it: no player rules, no level check, no feedback): its answer (0 refused, 1 fits
/// 2 the slot's item comes off, 3 and 4 both hands'), `slot` as it leaves it. None where the
/// lift declines (a gender-limited item, a creature or item the server doesn't hold).
pub fn can_equip(server: &Server, creature: u32, item: u32, slot: &mut u32) -> Option<u32> {
    tsl_items::can_equip::can_equip_item(&mut SimEquip::new(server), creature, item, slot, false, false, false).ok()
}

/// : whether the creature is proficient with the item.
pub fn proficient(server: &Server, creature: u32, item: u32) -> Option<bool> {
    tsl_items::can_equip::proficient(&SimEquip::new(server), creature, item).ok()
}

/// (UseItem's): whether the creature may use the item, not strict (no
/// race mismatch refusal, no full-health medical test); None where the standalone flow declines.
pub fn can_use_lenient(server: &Server, creature: u32, item: u32) -> Option<bool> {
    tsl_items::can_equip::can_use_item(&SimEquip::new(server), creature, item, false).ok()
}

/// for a creature at the given current and maximum hit points: whether
/// it may use the item (tsl-items' `can_use_item`); None where the standalone flow declines.
pub fn can_use(server: &Server, creature: u32, item: u32, hit_points: (i16, i16)) -> Option<bool> {
    let mut rules = SimEquip::new(server);
    rules.hit_points.push((creature, hit_points.0, hit_points.1));
    tsl_items::can_equip::can_use_item(&rules, creature, item, true).ok()
}
