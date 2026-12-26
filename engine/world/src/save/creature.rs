//! CSWSCreature::SaveCreature over tsl-world's creature: SaveStats with
//! SaveClassInfo, the creature's own fields, its equipment and inventory (SaveItem
//! each), the follow info and the object state.
//!
//! Modelled from the world's creature: every field the stats' and the creature's loaders read
//! (names, flags, abilities, appearance, alignment, the scripts, the classes, their spells per
//! day and known Force powers, a PC's level-up records, the skill ranks, the feats, the
//! spell-like abilities, the movement rate, the combat info but for its nodes), the items, the
//! visible list, the listen patterns, the position. Not held by the world (carried from the
//! struct the creature was loaded from, else unknown): what the rules work out (the saving
//! throws, armour class, current and maximum hit and Force points: the runtime adapter supplies
//! them from tsl-rules over the game's memory), the combat info's nodes, the activities and
//! animation states, the combat round, the follow info, and the object state's effects
//! variables and actions.

use crate::creature::Creature;
use crate::gff::{BYTE, CHAR, INT, SHORT};
use crate::object::resref_of_text;

use super::gff::{F, Out};
use super::objects::Ctx;

/// SaveCreature's script labels, in slot order.
const SCRIPTS: [&str; 14] = [
    "ScriptHeartbeat",
    "ScriptOnNotice",
    "ScriptSpellAt",
    "ScriptAttacked",
    "ScriptDamaged",
    "ScriptDisturbed",
    "ScriptEndRound",
    "ScriptDialogue",
    "ScriptSpawn",
    "ScriptRested",
    "ScriptDeath",
    "ScriptUserDefine",
    "ScriptOnBlocked",
    "ScriptEndDialogue",
];

pub const OBJECT_STATE: [&str; 4] = ["EffectList", "VarTable", "SWVarTable", "ActionList"];

/// The value of `label` from the carried struct, or `value`: a field the world holds a slot for
/// but its loader doesn't fill (the activities, the animation).
fn carry_or(w: &mut Out, label: &str, ctx: &Ctx, value: F) {
    match ctx.carried.and_then(|c| c.get(label)) {
        Some(f) => w.push(label, f.clone()),
        None => w.push(label, value),
    }
}

/// SaveObjectState: the carried effects, variables and actions when `ctx.carried` is present,
/// else fresh empty lists (`EffectList`, `VarTable`, `SWVarTable`, `ActionList`), then `Commandable`.
pub fn object_state(w: &mut Out, ctx: &Ctx, commandable: Option<u32>) {
    if ctx.carried.is_some() {
        w.carry_block(&OBJECT_STATE, ctx.carried, ctx.whole, "the object state (effects, variables, actions)");
    } else {
        w.list("EffectList", Vec::new());
        super::git::fresh_variables(w);
        w.list("ActionList", Vec::new());
    }
    match commandable {
        Some(v) => w.byte("Commandable", v),
        None => w.carry("Commandable", ctx.carried, BYTE, "Commandable"),
    }
}

/// (SaveStats' last step): the stats' CSWSCombatInfo as a CombatInfo struct (id
/// 0xcaaa), the attack and damage nodes in lists of their own. (SaveStats first refreshes the
/// hands' items' names and the right one's damage dice: the caller's, `Creature::combat_info`
/// as held here.)
pub fn combat_info(ci: &crate::stats::CombatInfo, carried: Option<&Out>) -> Out {
    let mut c = Out::new(0xcaaa);
    for (i, (label, signed)) in crate::stats::COMBAT_INFO_HEAD.into_iter().enumerate() {
        if signed {
            c.char(label, ci.head[i] as u32);
        } else {
            c.byte(label, ci.head[i] as u32);
        }
    }
    c.byte("OffHandWeaponEq", ci.off_hand_weapon & 0xff);
    c.byte("OffHandCritRng", ci.off_hand_crit[0] as u32);
    c.byte("OffHandCritMult", ci.off_hand_crit[1] as u32);
    c.dword("LeftEquip", ci.left_equip);
    c.dword("RightEquip", ci.right_equip);
    c.string("LeftString", &ci.left_string);
    c.string("RightString", &ci.right_string);
    c.byte("DamageDice", ci.damage_dice as u32);
    c.byte("DamageDie", ci.damage_die as u32);
    for (label, id, nodes, damage) in [("AttackList", 0xaaee, &ci.attacks, false), ("DamageList", 0xddee, &ci.damages, true)] {
        if ci.nodes_pending {
            c.carry(label, carried, crate::gff::LIST, "the combat info's nodes (UpdateCombatInformation's: not modelled)");
            continue;
        }
        let elements = nodes
            .iter()
            .map(|n| {
                let mut e = Out::new(id);
                e.char("Modifier", n.bytes[0] as u32);
                if damage {
                    e.byte("ModifierType", n.bytes[1] as u32);
                }
                e.byte("WeaponWield", n.bytes[2] as u32);
                e.byte("VersusGoodEvil", n.bytes[3] as u32);
                e.byte("VersusRace", n.bytes[4] as u32);
                e
            })
            .collect();
        c.list(label, elements);
    }
    c
}

impl Creature {
    /// SaveStats as SaveCreature calls it (the creature out of the party for the
    /// call: its gold, components and chemicals are its own).
    pub fn save_stats(&self, w: &mut Out, ctx: &Ctx) {
        let st = &self.stats;
        let o = &self.object;
        w.loc("FirstName", &st.first_name);
        w.loc("LastName", &st.last_name);
        w.loc("Description", &st.description);
        w.byte("IsPC", st.is_pc);
        w.string("Tag", &o.tag);
        w.resref("Conversation", &st.conversation);
        w.byte("Interruptable", st.interruptable);
        w.int("Age", st.age);
        w.byte("Gender", st.gender as u32);
        w.byte("Race", st.race as u32);
        w.string("Subrace", &st.subrace);
        w.byte("SubraceIndex", st.subrace_index as u32);
        w.byte("StartingPackage", st.starting_package as u32);
        w.string("Deity", &st.deity);
        w.byte("MClassLevUpIn", (st.rules.class_count as u32).wrapping_sub(1));
        for (label, v) in [("willbonus", st.will_bonus), ("fortbonus", st.fort_bonus), ("refbonus", st.ref_bonus)] {
            w.short(label, v as i8 as i32 as u32);
        }
        w.dword("Gold", self.gold);
        w.dword("ItemComponent", self.item_component);
        w.dword("Chemicals", self.chemicals);
        let computed = if ctx.carried.is_none() { Some(self.rules_values(ctx.rules)) } else { None };
        let derived = ctx.carried.or(computed.as_ref());
        for label in ["RefSaveThrow", "WillSaveThrow", "FortSaveThrow"] {
            w.carry(label, derived, CHAR, "a saving throw (rules)");
        }
        w.carry("ArmorClass", derived, SHORT, "GetArmorClass (rules)");
        for (i, label) in crate::creature::ABILITIES.into_iter().enumerate() {
            w.byte(label, st.abilities[i] as u32);
        }
        w.byte("NaturalAC", st.natural_ac as u32);
        w.word("SoundSetFile", self.sound_set as u32);
        w.byte("Plot", o.plot);
        w.byte("Disarmable", self.disarmable);
        w.byte("Min1HP", o.min_one_hp);
        w.byte("PartyInteract", self.party_interact);
        w.byte("NotReorienting", (self.not_reorienting == 0) as u32);
        w.byte("Hologram", self.hologram);
        w.byte("IgnoreCrePath", self.ignore_cre_path as u32);
        w.byte("MultiplierSet", self.multiplier_set as u32);
        w.byte("PCLevelAtSpawn", self.pc_level_at_spawn as u32);
        w.byte("WillNotRender", self.will_not_render);
        w.byte("Confused", self.confused);
        w.byte("BodyBag", self.body_bag as u32);
        w.short("HitPoints", o.max_hp & 0xffff);
        for (label, fallback) in [
            ("CurrentHitPoints", o.current_hp & 0xffff),
            ("MaxHitPoints", o.max_hp & 0xffff),
            ("PregameCurrent", o.current_hp & 0xffff),
        ] {
            match derived.and_then(|c| c.get(label)) {
                Some(f) => w.push(label, f.clone()),
                None if ctx.carried.is_none() => w.short(label, fallback),
                None => w.unknown(label, SHORT, "hit points the rules work out"),
            }
        }
        w.short("ForcePoints", st.force_points as u32);
        match derived.and_then(|c| c.get("CurrentForce")) {
            Some(f) => w.push("CurrentForce", f.clone()),
            None if ctx.carried.is_none() => w.short("CurrentForce", st.rules.current_force_points as u16 as u32),
            None => w.unknown("CurrentForce", SHORT, "Force points the rules work out"),
        }
        w.int("BonusForcePoints", self.bonus_force_points);
        w.int("AssignedPup", self.assigned_pup);
        w.int("PlayerCreated", self.player_created);
        match derived.and_then(|c| c.get("MaxForcePoints")) {
            Some(f) => w.push("MaxForcePoints", f.clone()),
            None if ctx.carried.is_none() => w.short("MaxForcePoints", st.force_points as u32),
            None => w.unknown("MaxForcePoints", SHORT, "GetMaxForcePoints (rules)"),
        }
        w.dword("Experience", st.experience);
        match st.speeds {
            Some(speeds) => w.byte("MovementRate", speeds.row as u32),
            None => w.carry("MovementRate", ctx.carried, BYTE, "the movement rate"),
        }
        if o.portrait_id == 0xffff {
            w.resref("Portrait", &st.portrait);
        } else {
            w.word("PortraitId", o.portrait_id as u32);
        }
        w.byte("GoodEvil", st.good_evil as u32);
        w.char("BaseCNPCAlignment", st.base_alignment as u32);
        w.char("FuryDamageBonus", st.fury_damage_bonus as u32);
        w.dword("CurrentForm", self.current_form);
        for (i, label) in ["Color_Skin", "Color_Hair", "Color_Tattoo1", "Color_Tattoo2"].into_iter().enumerate() {
            w.byte(label, st.colors[i] as u32);
        }
        w.int("Phenotype", st.phenotype as u32);
        w.word("Appearance_Type", st.appearance_type as u32);
        w.byte("Appearance_Head", st.head as u32);
        w.byte("DuplicatingHead", st.duplicating_head as u32);
        w.byte("UseBackupHead", st.use_backup_head);
        w.byte("Tail", st.head_extra[0] as u32);
        w.byte("Wings", st.head_extra[1] as u32);
        w.word("FactionID", st.faction);
        w.float("BlindSpot", st.blind_spot);
        w.float("ChallengeRating", st.challenge_rating);
        w.int("AIState", st.ai_state as u32);
        self.save_class_info(w, ctx);
        let carried = match ctx.carried.and_then(|c| c.get("CombatInfo")) {
            Some(F::Struct(s)) => Some(s),
            _ => None,
        };
        w.structure("CombatInfo", combat_info(&st.combat_info, carried));
    }

    /// CSWSCreatureStats::SaveClassInfo: the class slots (a Jedi class's spells per
    /// day: one element of id 0x4567 with the uses left, the known Force powers of
    /// kind 0), a PC's level-up records, the
    /// skill ranks, the feats, the spell-like abilities.
    pub fn save_class_info(&self, w: &mut Out, ctx: &Ctx) {
        let r = &self.stats.rules;
        let classes = (0..r.class_count as usize)
            .map(|slot| {
                let c = r.classes.get(slot);
                let mut e = Out::new(2);
                e.int("Class", r.slot_class(slot as u8) as u32);
                e.short("ClassLevel", c.map_or(0, |c| c.level as u32));
                if tsl_rules::tables::is_jedi(r.slot_class(slot as u8) as i32) {
                    let mut day = Out::new(0x4567);
                    day.byte("NumSpellsLeft", c.map_or(0, |c| c.spell_uses as u32));
                    e.list("SpellsPerDayList", vec![day]);
                }
                let known = c.map_or(&[][..], |c| &c.known[0][..]);
                if !known.is_empty() {
                    let spells = known
                        .iter()
                        .map(|&s| {
                            let mut x = Out::new(3);
                            x.word("Spell", s as u32);
                            x
                        })
                        .collect();
                    e.list("KnownList0", spells);
                }
                e
            })
            .collect();
        w.list("ClassList", classes);
        // A PC's level-up records, unless the party table's holds a creature (the
        // context says, or the carried struct whether they were written).
        let decided = ctx.level_records;
        if self.stats.is_pc != 0 && decided.is_none() && !ctx.whole && ctx.carried.is_some() {
            w.opaque("a PC's level-up records");
        }
        let level_records = self.stats.is_pc != 0 && decided.unwrap_or(ctx.whole && ctx.carried.is_none_or(|c| c.get("LvlStatList").is_some()));
        if level_records {
            let level: usize = r.classes.iter().take(r.class_count as usize).map(|c| c.level as usize).sum();
            let records = r
                .level_stats
                .iter()
                .take(level)
                .enumerate()
                .map(|(i, l)| {
                    let mut e = Out::new(0);
                    if i != 0 && l.ability != 6 {
                        e.byte("LvlStatAbility", l.ability as u32);
                    }
                    e.byte("LvlStatHitDie", l.hit_die as u32);
                    e.byte("LvlStatForce", l.force as u32);
                    e.byte("LvlStatClass", l.class as u32);
                    for (label, spells) in [("KnownList0", &l.known), ("KnownRemoveList0", &l.removed)] {
                        if spells.len() as u8 != 0 {
                            let elements = spells
                                .iter()
                                .take(spells.len() as u8 as usize)
                                .map(|&s| {
                                    let mut x = Out::new(0);
                                    x.word("Spell", s);
                                    x
                                })
                                .collect();
                            e.list(label, elements);
                        }
                    }
                    e.word("SkillPoints", l.skill_points as u32);
                    let skills = l
                        .skill_changes
                        .iter()
                        .map(|&rank| {
                            let mut x = Out::new(0);
                            x.byte("Rank", rank as u32);
                            x
                        })
                        .collect();
                    e.list("SkillList", skills);
                    let feats = l
                        .feats
                        .iter()
                        .take(l.feats.len() as u16 as usize)
                        .map(|&f| {
                            let mut x = Out::new(0);
                            x.word("Feat", f as u32);
                            x
                        })
                        .collect();
                    e.list("FeatList", feats);
                    e
                })
                .collect();
            w.list("LvlStatList", records);
        }
        w.word("SkillPoints", r.skill_points as u32);
        let skills = (0..8)
            .map(|i| {
                let mut x = Out::new(0);
                x.byte("Rank", r.skill_ranks.get(i).copied().unwrap_or(0) as u8 as u32);
                x
            })
            .collect();
        w.list("SkillList", skills);
        if !r.feats.is_empty() {
            let feats = r
                .feats
                .iter()
                .map(|&f| {
                    let mut x = Out::new(1);
                    x.word("Feat", f as u32);
                    x
                })
                .collect();
            w.list("FeatList", feats);
        }
        if !r.spell_like.is_empty() {
            let abilities = r
                .spell_like
                .iter()
                .map(|s| {
                    let mut x = Out::new(4);
                    x.word("Spell", s.spell as u32);
                    x.byte("SpellFlags", s.ready as u32);
                    x.byte("SpellCasterLevel", s.uses as u32);
                    x
                })
                .collect();
            w.list("SpecAbilityList", abilities);
        }
    }

    /// CSWSCreature::SaveCreature into a list element (after the ObjectId its list's
    /// saver writes): the stats, the creature's fields, the items in their slots (struct id the
    /// slot's bit, in slot order) and the inventory, the perception list and combat round
    /// more fields, the expressions, the position and orientation, the follow info, and the
    /// object state.
    pub fn save_into(&self, w: &mut Out, ctx: &Ctx) {
        let o = &self.object;
        self.save_stats(w, ctx);
        carry_or(w, "DetectMode", ctx, F::Value(BYTE, self.field(crate::creature_new::DETECT_MODE, 1)));
        carry_or(w, "StealthMode", ctx, F::Value(BYTE, self.stealth_mode as u32));
        w.int("CreatureSize", self.creature_size);
        w.byte("IsDestroyable", self.is_destroyable);
        w.byte("IsRaiseable", self.is_raiseable);
        w.byte("DeadSelectable", self.dead_selectable);
        for (i, label) in SCRIPTS.into_iter().enumerate() {
            w.resref(label, &resref_of_text(&self.scripts[i]));
        }
        if ctx.inventory {
            let mut equipment: Vec<&(u32, crate::item::Item)> = self.equipment.iter().collect();
            equipment.sort_by_key(|(slot, _)| *slot);
            let elements = equipment
                .into_iter()
                .map(|(slot, item)| {
                    let mut e = Out::new(*slot);
                    e.dword("ObjectId", item.object.id.0);
                    item.save_into(&mut e, &ctx.with(ctx.element_with_id("Equip_ItemList", item.object.id)));
                    e
                })
                .collect();
            w.list("Equip_ItemList", elements);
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
        } else {
            w.opaque("Equip_ItemList, ItemList (SaveItem)");
        }
        let perceived = self
            .perception
            .iter()
            .map(|p| {
                let mut e = Out::new(0);
                e.dword("ObjectId", p.id);
                e.byte("PerceptionData", p.saved_data() as u32);
                e
            })
            .collect();
        w.list("PerceptionList", perceived);
        w.carry_block(&["CombatRoundData"], ctx.carried, ctx.whole, "CombatRoundData");
        w.dword("AreaId", o.area.0);
        w.byte("AmbientAnimState", self.ambient_animation as u32);
        carry_or(w, "Animation", ctx, F::Value(INT, o.animation));
        w.byte("CreatnScrptFird", self.creation_script_fired);
        w.byte("PM_IsDisguised", self.is_disguised);
        if self.is_disguised == 1 {
            w.word("PM_Appearance", self.disguise_appearance as u32);
        }
        w.byte("Listening", self.listening);
        // : the listen patterns, when there are any (struct id 5).
        if !self.expressions.is_empty() {
            let elements = self
                .expressions
                .iter()
                .map(|(number, pattern)| {
                    let mut e = Out::new(5);
                    e.int("ExpressionId", *number as u32);
                    e.string("ExpressionString", pattern);
                    e
                })
                .collect();
            w.list("ExpressionList", elements);
        }
        w.byte("ForceAlwaysUpdate", self.force_always_update);
        for (i, label) in ["XPosition", "YPosition", "ZPosition"].into_iter().enumerate() {
            w.float(label, o.position[i]);
        }
        for (i, label) in ["XOrientation", "YOrientation", "ZOrientation"].into_iter().enumerate() {
            w.float(label, o.orientation[i]);
        }
        w.int("JoiningXP", self.joining_xp);
        w.int("BonusForcePoints", self.bonus_force_points);
        w.int("AssignedPup", self.assigned_pup);
        w.int("PlayerCreated", self.player_created);
        if ctx.carried.and_then(|c| c.get("FollowInfo")).is_some() {
            w.carry_block(&["FollowInfo"], ctx.carried, ctx.whole, "the follow info (not held by the world)");
        } else if self.follow_info.is_some() {
            self.save_follow_info(w);
        }
        if ctx.carried.is_none() && !self.effects.is_empty() {
            let mut effects = Vec::with_capacity(self.effects.len());
            for e in &self.effects {
                let mut out = Out::new(2);
                if crate::effects::save_game_effect(&e.data, &mut out).is_ok() {
                    effects.push(out);
                }
            }
            w.list("EffectList", effects);
            super::git::fresh_variables(w);
            w.list("ActionList", Vec::new());
            w.byte("Commandable", self.commandable);
        } else {
            object_state(w, ctx, Some(self.commandable));
        }
    }
}

impl Creature {
    /// SaveStats' values the rules work out, for the creature as it stands: the saving throws
    /// GetArmorClass, the current and maximum hit and Force points (tsl-rules over the world's
    /// creature, what the runtime adapter does over the game's memory: `rules_values` in
    /// legacy-hook/src/areas/stats.rs). SaveCreature asks them with the creature out of the
    /// party. A value the rules leave out is left out.
    pub fn rules_values(&self, rules: &dyn crate::rules::Rules) -> Out {
        let mut out = Out::new(0);
        let mut alone = self.clone();
        alone.party_member = 0;
        let (current, base_max) = (self.object.current_hp as u16 as i16, self.object.max_hp as u16 as i16);
        let (current_force, base_force) = (self.stats.rules.current_force_points, self.stats.force_points as i16);
        let values = alone.ruled(rules, |v, id| {
            use tsl_rules::Creatures;
            let stats = v.creature_stats(id);
            let saves = stats.map(|s| {
                [
                    ("RefSaveThrow", tsl_rules::stats::reflex_save(v, s, false)),
                    ("WillSaveThrow", tsl_rules::stats::will_save(v, s, false)),
                    ("FortSaveThrow", tsl_rules::stats::fort_save(v, s, false)),
                ]
            });
            (
                saves,
                tsl_rules::creature::armor_class(v, id),
                tsl_rules::creature::max_hit_points_virtual(v, id, true),
                tsl_rules::creature::max_force_points(v, id),
            )
        });
        let Some((saves, ac, max, max_force)) = values else { return out };
        for (label, v) in saves.into_iter().flatten() {
            if let Ok(v) = v {
                out.char(label, v as u32);
            }
        }
        if let Ok(ac) = ac {
            out.short("ArmorClass", ac as u16 as u32);
        }
        if let Ok(max) = max {
            out.short("CurrentHitPoints", current.wrapping_sub(max.wrapping_sub(base_max)) as u16 as u32);
            out.short("MaxHitPoints", max as u16 as u32);
            out.short("PregameCurrent", current as u16 as u32);
        }
        if let Ok(max_force) = max_force {
            out.short("CurrentForce", current_force.wrapping_sub(max_force.wrapping_sub(base_force)) as u16 as u32);
            out.short("MaxForcePoints", max_force as u16 as u32);
        }
        out
    }
}
