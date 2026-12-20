//! tsl-world's side of creature_template.rs: PostProcess's steps over a [`Creature`] (both of
//! git.rs's loaders and `Creature::load` run [`post_process`] through [`CreaturePost`]).

use crate::creature::Creature;
use crate::creature_template::{PostCall, PostSteps, post_process};
use crate::rules::Rules;

/// The PC faction's id.
pub const PC_FACTION: u32 = 0;

/// The creature's PostProcess: its stats, its effects with the rules' handlers.
pub struct CreaturePost<'c> {
    pub creature: &'c mut Creature,
    pub rules: &'c dyn Rules,
    /// as PostProcess writes it.
    pub pc: u32,
    /// The creature is the player's (CSWSPlayer's names it: LoadCreatureData and
    /// LoadCharacterFromIFO call PostProcess on it), so its racial type effect is applied
    /// with the player's handlers (`apply_race_effect_handled`).
    pub player: bool,
}

impl PostSteps for CreaturePost<'_> {
    fn stats_is_pc(&mut self) -> u32 {
        self.creature.stats.is_pc
    }
    fn stats_faction(&mut self) -> u32 {
        self.creature.stats.faction
    }
    fn set_stats_faction(&mut self, id: u32) {
        self.creature.stats.faction = id;
    }
    fn set_stats_faction_joined(&mut self, _id: u32) {}
    fn equipped_items(&mut self) -> Vec<u32> {
        self.creature.equipment.iter().map(|(_, i)| i.object.id.0).collect()
    }
    fn repository_items(&mut self) -> Vec<u32> {
        self.creature.inventory.iter().map(|i| i.object.id.0).collect()
    }
    fn set_pc(&mut self, value: u32) {
        self.pc = value;
    }
    fn pc(&mut self) -> u32 {
        self.pc
    }
    /// The faction manager and its PC faction are there whenever a creature loads: the
    /// module's factions are made before its creatures (CFactionManager::CreateDefaultFactions
    /// makes the PC faction first, LoadFactions numbers them by row, so the PC
    /// faction is id 0).
    fn pc_faction(&mut self) -> bool {
        true
    }
    fn faction_exists(&mut self, _id: u32) -> bool {
        true
    }
    fn current_hit_points(&mut self) -> i16 {
        self.creature.object.current_hit_points() as u16 as i16
    }
    fn set_commandable(&mut self, value: u32) {
        self.creature.commandable = value;
    }
    fn set_word_1114(&mut self, _value: u16) {}
    fn set_raiseable(&mut self, value: u32) {
        self.creature.is_raiseable = value;
    }
    fn call(&mut self, call: PostCall) {
        match call {
            // AddMember puts the id back.
            PostCall::JoinFaction(id) => self.creature.stats.faction = id,
            PostCall::JoinHostile1(_) => self.creature.stats.faction = 1,
            PostCall::JoinPcFaction => self.creature.stats.faction = PC_FACTION,
            PostCall::RaceEffect => self.creature.apply_race_effect_handled(self.rules, self.player),
            // The creature's SetAnimation(0x2718): a death animation is stored as asked.
            PostCall::DeadAnimation => self.creature.object.set_animation(0x2718),
            PostCall::AiLevel4 | PostCall::ItemFlag8 { .. } | PostCall::ModuleTag | PostCall::PathfindingSizes | PostCall::UpdateAppearance => {}
        }
    }
}

impl Creature {
    /// CSWSCreature::PostProcess (creature_template.rs `post_process`) on this creature.
    pub fn post_process(&mut self, rules: &dyn Rules) {
        self.post_process_as(rules, false);
    }

    /// PostProcess on the creature the player's character file or module.ifo made (`player`: its
    /// effects' handlers see it as the player's). A PC joins the PC faction here: the new game's
    /// character file carries no FactionID, so this is where the Exile gets faction 0.
    pub fn post_process_as(&mut self, rules: &dyn Rules, player: bool) {
        let mut p = CreaturePost { creature: self, rules, pc: 0, player };
        post_process(&mut p);
    }
}
