//! tsl-rules' traits over tsl-world: the rules read the creatures, their equipped items and
//! effects as tsl-world loaded them, and CSWRules' tables (`tables::RuleTables`), so a
//! creature loaded here gets the answers the game's gets (rules/equivalence.rs in
//! legacy-hook checks that on every creature of the install and the test saves).
//!
//! Why here and not in tsl-sim: the game's loaders call the rules while loading (the score
//! setters cache CalcStatModifier(GetXStat), ReadStatsFromGff works the current hit and Force
//! points out with GetLevel and GetMaxHitPoints, a missing skill rank defaults to
//! GetSkillRank), so tsl-world's loaders need them; the traits sit next to the data they read.
//! What tsl-world doesn't hold yet - the visible list, the party table, the client's party,
//! rand's seed, the level cap and difficulty - comes from `RulesServer`, which tsl-sim will
//! fill from its state; the writes the attack functions make (notes, the off-hand counter) are
//! recorded in `writes` for the caller to apply.
//!
//! Handles: creatures (their stats, inventory, combat round) by ObjectId; an equipped item by
//! its owner and index; tables by row.

use std::collections::HashMap;
use std::ops::Deref;

use tsl_rules::world_timer::WorldTimer;
use tsl_rules::{
    Ability, AcPart, Answer, AreaEffects, BaseItemField, ClassTable, CombatRounds, CreatureEffectField, CreatureStats, Creatures, EffectGroup, EffectLists, EffectPayloads, EffectTicks,
    Effects, FeatList, Handles, Items, Left, Links, Need, Note, RoundField, Save, Server, SpellLike, StatsEffectField, Tables, attributes, effect_extra, effect_handlers, effect_list, effect_small, game_effect, payloads,
};

use crate::creature::Creature;
use crate::effects::{EFFECT_PTRS, Effect, GameEffect};
use crate::item::Item;
use crate::object::{INVALID, ObjectId};
use crate::properties::ItemProperty;
use crate::tables::RuleTables;

/// Minimum cumulative alignment activity (`LS + DS + weighted Purple`) required before ANY
/// Undivided Balance Charisma bonus activates (equal to reaching full Light `100` or full Dark `0`).
pub const UNDIVIDED_BALANCE_MIN_ALIGN_TOTAL: u32 = 50;
/// Tight active Undivided Balance window around dead center `50` (`40..=60`).
pub const UNDIVIDED_BALANCE_WINDOW_MIN: u16 = 40;
pub const UNDIVIDED_BALANCE_WINDOW_MAX: u16 = 60;
/// Exact Base Jedi Undivided Mastery Charisma cap (`+3 CHA`).
pub const UNDIVIDED_BALANCE_CHA_CAP: u8 = 3;

/// Computes the earned, tight, proximity-scaled Undivided Balance Charisma bonus (`0..=3`):
/// - `cumulative_alignment_total < 50` -> `0` (zero free early-game balance buffs!).
/// - `good_evil` outside `40..=60` -> `0`.
/// - `40..=42` / `58..=60` -> `+1 CHA`.
/// - `43..=45` / `55..=57` -> `+2 CHA`.
/// - `46..=54` (dead center `50` peak) -> `+3 CHA` Base Mastery cap.
#[inline]
pub const fn proximity_balance_cha_bonus(
    good_evil: u16,
    cumulative_alignment_total: u32,
) -> u8 {
    if cumulative_alignment_total < UNDIVIDED_BALANCE_MIN_ALIGN_TOTAL {
        return 0;
    }
    if good_evil < UNDIVIDED_BALANCE_WINDOW_MIN || good_evil > UNDIVIDED_BALANCE_WINDOW_MAX {
        return 0;
    }
    let dist = good_evil.abs_diff(50);
    if dist <= 4 {
        UNDIVIDED_BALANCE_CHA_CAP
    } else if dist <= 7 {
        2
    } else {
        1
    }
}

/// The server's state the rules read besides the objects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RulesServer {
    /// The global number G_PC_LEVEL (None: unknown, scaled creatures' levels are left).
    pub pc_level: Option<i32>,
    /// CSWPartyTable : an NPC played in the player's place (-1 none).
    pub played_npc: i32,
    /// The party table's members (NPC numbers), the NPCs' availability and object ids.
    pub party: Vec<u32>,
    pub npc_available: [u32; 12],
    pub npc_objects: [u32; 12],
    /// The client's party, by its characters' (server) ids.
    pub client_party: Vec<u32>,
    pub max_level: i32,
    pub difficulty: u32,
    /// rand's seed.
    pub rand_seed: u32,
    /// The world time (calendar day, time of day) and the world timer's day.
    pub world_time: (u32, u32),
    pub timer: WorldTimer,
    /// The effect id counter: CGameEffect(1) takes the next.
    pub effect_counter: u64,
    pub damage_slot: i32,
    /// `CServerInfo ` (`CServerInfo::SetDifficultyLevel(2)` at `0x5370xx`), indexing
    /// `difficulty.2da` columns (0 dmeasy, 1 easy, 2 normal, 3 hardcore, 4 dmplayers). Distinct
    /// from `difficulty` (`CClientOptions +4`: 0 Easy, 1 Normal, 2 Difficult) which indexes
    /// `difficultyopt.2da` (`MULTIPLIER`).
    pub server_difficulty_level: u32,
    /// The player's creature (CServerExoApp::GetPlayerCreatureId; OBJECT_INVALID for none).
    pub player: u32,
    /// Co-op: the creatures other players drive (each a guest's party member). The combat round
    /// treats them as player characters (their next round's attacks, no AI round-end script).
    pub extra_players: Vec<u32>,
    /// The module's object id (CServerExoApp::GetModule + 0x20; OBJECT_INVALID for none).
    pub module: u32,
    /// The in-game GUI's : a conversation is active (poison doesn't tick meanwhile).
    pub conversation_active: bool,
    /// The cast-spell properties of the party's items (`ai_view::repository_casts_of`; None: not
    /// given), which the talent choice reads for a party member in place of its own inventory.
    pub party_item_casts: Option<Vec<tsl_ai::talent::CastProperty>>,
    /// The module's list : the creatures under sanctuary (effect 63 adds and removes).
    pub sanctuary: Vec<u32>,
    /// CFactionManager, the last NPC faction GetIsNPCFaction allows (None: no faction manager
    /// known; effect 115 is then left).
    pub npc_factions: Option<i32>,
    /// Project Redemption Tactical Savant (`PR_INT_COMBAT > 0`): adds positive Intelligence
    /// modifier to party Attack Roll, Damage, and Defense (`ceil(INT_mod / 2)`) in Classic Combat.
    pub tactical_int_combat: bool,
    /// Project Redemption Undivided Balance Charisma buff (`Some((exile_id, cha_bonus))` where
    /// `cha_bonus` scales cleanly `1..=3` by closeness to dead center `50` inside `40..=60` once
    /// `>= 50` cumulative alignment shifts are earned; `None` when inactive).
    pub balance_cha_bonus: Option<(u32, u8)>,
    /// Project Redemption Section 7.4 Undivided Prestige Mastery bonus
    /// (`Some((exile_id, int_bonus, wis_bonus, cha_bonus))` inside `35..=65` @ Tier 2 when the
    /// Exile holds the matching Echo Prestige class slot `0x0b/0x0d/0x0c`; `None` inactive).
    pub undivided_prestige_bonus: Option<(u32, i8, i8, i8)>,
}

impl Default for RulesServer {
    /// No PC level known, the player playing itself, no party, a level cap of 50 and the
    /// normal difficulty (1), MSVC's initial seed (1), day 0 of a world timer of 2 minutes an
    /// hour (the modules' usual), effect ids from 1.
    fn default() -> RulesServer {
        RulesServer {
            pc_level: None,
            played_npc: -1,
            party: Vec::new(),
            npc_available: [0; 12],
            npc_objects: [INVALID.0; 12],
            client_party: Vec::new(),
            max_level: 50,
            difficulty: 1,
            server_difficulty_level: 2,
            rand_seed: 1,
            world_time: (0, 0),
            timer: WorldTimer { ms_per_day: 2_880_000, seconds_per_day: 2880 },
            effect_counter: 1,
            damage_slot: 0,
            player: INVALID.0,
            extra_players: Vec::new(),
            module: INVALID.0,
            conversation_active: false,
            party_item_casts: None,
            sanctuary: Vec::new(),
            npc_factions: None,
            tactical_int_combat: false,
            balance_cha_bonus: None,
            undivided_prestige_bonus: None,
        }
    }
}

impl RulesServer {
    /// Sets `balance_cha_bonus` for `exile_id` from live `(good_evil, cumulative_alignment_total)`
    /// using the canonical earned `>= 50` gate and tight `40..=60` proximity curve (`+1/+2/+3 CHA`).
    pub fn set_exile_undivided_balance(
        &mut self,
        exile_id: u32,
        good_evil: u16,
        cumulative_alignment_total: u32,
    ) {
        let bonus = proximity_balance_cha_bonus(good_evil, cumulative_alignment_total);
        self.balance_cha_bonus = (bonus > 0).then_some((exile_id, bonus));
    }
}

/// An event the poison and disease ticks queue (CServerAIMaster::AddEventDeltaTime(0, 0,
/// creator, target, kind, effect)): kind 5 applies `effect` (one the tick made) to the target,
/// 0xe removes it (the ticking effect: `key` names it in the target's list).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectEvent {
    pub creator: u32,
    pub target: ObjectId,
    pub kind: u32,
    pub key: u32,
    pub effect: GameEffect,
}

/// What the attack functions wrote: notes in an attack of a creature's round, the round's
/// off-hand counter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuleWrites {
    pub notes: Vec<(ObjectId, u8, Note, u32)>,
    pub offhand_attacks: Vec<(ObjectId, u32)>,
    /// Feedback messages the effect handlers sent (creature, message).
    pub feedback: Vec<(ObjectId, u32)>,
    /// Deaths UpdateAttributesOnEffect scheduled (a creature, the effect's creator): the
    /// game's AddEventDeltaTime(0, 0, creator, creature, 5, a death effect), for the sim's
    /// event queue.
    pub deaths: Vec<(ObjectId, u32)>,
    /// The poison and disease ticks' events, for the same queue.
    pub events: Vec<EffectEvent>,
    /// Scripts a disease tick runs on an object.
    pub scripts: Vec<(Vec<u8>, ObjectId)>,
    /// Floaty text to a creature (DisplayFloatyDataToSelf) and visuals played on an area
    /// (PlayVisualEffect: the area, the visual, the position).
    pub floaties: Vec<(ObjectId, u32)>,
    pub visuals: Vec<(ObjectId, i32, [u32; 3])>,
    /// Area-of-effect effects applied to an object: the object, the effect's key
    /// in its list (or loose) and the effect as it was; the simulation makes the
    /// CSWSAreaOfEffectObject and writes its id into the effect's object 0.
    pub aoe_applied: Vec<(ObjectId, u32, GameEffect)>,
    /// Area-of-effect effects applied to a location (CSWSArea::ApplyEffect): the area, position
    /// bits, orientation bits, and effect; the simulation spawns the stationary AoE object.
    pub aoe_at_location: Vec<(ObjectId, [u32; 3], u32, GameEffect)>,
    /// Area-of-effect effects removed: the area of effect id held in each effect's
    /// object 0, whose DESTROY_OBJECT event is queued when the object exists.
    pub aoe_removed: Vec<u32>,
    /// The visual effects the clients were sent (the object they were applied to, what was
    /// sent): the effect handlers' presentation, recorded and not drawn.
    pub client_visuals: Vec<(ObjectId, tsl_rules::effect_extra::ClientVisual)>,
    /// What levelling up asked of the rest of the game (levelup_view.rs), in order.
    pub level_calls: Vec<crate::levelup_view::LevelCall>,
}

/// An equipped item: its creature and its index in the creature's equipment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemRef {
    pub owner: ObjectId,
    pub index: u16,
}

/// A creature the view reads (a loader's, the rules') or changes (applying and removing
/// effects).
pub enum Held<'a> {
    Shared(&'a Creature),
    Owned(&'a mut Creature),
}

impl Deref for Held<'_> {
    type Target = Creature;
    fn deref(&self) -> &Creature {
        match self {
            Held::Shared(c) => c,
            Held::Owned(c) => c,
        }
    }
}

/// The rules' view of tsl-world.
pub struct RulesView<'a> {
    pub tables: &'a RuleTables,
    pub creatures: Vec<Held<'a>>,
    pub server: RulesServer,
    pub writes: RuleWrites,
    /// Effects in no creature's list: made to be applied, or removed and not yet destroyed.
    pub loose: Vec<Effect>,
    /// An effect type whose handler is the game's (not modelled yet): answer as its kind
    /// suggests (an instant damage, heal or link isn't kept, anything else is; a removal takes
    /// it off) instead of Left. The standalone engine's stopgap, and the equivalence tests'
    /// (the runtime test fakes answer so).
    pub answer_unmodelled: bool,
    /// The instant damage, heal, link and visual handlers run (the default). The DLL's
    /// equivalence images answer them as the game's unlifted handlers (an instant effect not
    /// kept, nothing done) and turn this off to compare like with like.
    pub instant_handlers: bool,
    /// The death effect's handler runs (the default). The DLL's equivalence images of the damage
    /// handler turn it off: the adapter there applies the death effect as the game's call, which
    /// the view then keeps in the list as the unlifted handler's answer.
    pub death_handler: bool,
    /// EndCombatRound, called by the death handler, is the crate's own (the default). The DLL's
    /// equivalence images turn it off: the adapter there calls the game's, and the view only
    /// records the call (`combat.round_ends`).
    pub round_end_lifted: bool,
    /// The state handlers run (8, 9, 18, 20, 1/3, 41, 42: tsl-rules' effect_state; the
    /// default). The DLL's equivalence images turn it off to answer them as the game's.
    pub state_handlers: bool,
    /// Effect 31's handlers
    /// run, recorded in `writes` for the simulation (aoe.rs) to make or end the object; off by
    /// default (the game's handler stays unmodelled).
    pub area_effects: bool,
    /// The small handlers run (tsl-rules' effect_small: the bonus feat 83, the icon 67, the
    /// Force shield 107, the player-class effects 108 and 109; the default). Off: answered as
    /// the game's unlifted handlers (an equivalence image's like with like).
    pub small_handlers: bool,
    /// What the combat code sent, scheduled and asked of the rest of the server.
    pub combat: crate::combat_view::CombatRecord,
    /// The reputations the combat code may ask, as (a, b, how b regards a) - b's
    /// CSWSObject::GetReputation(a): the simulation fills them from its factions, both ways
    /// for the creature it views from; a pair not here is Left.
    pub reputations: Vec<(u32, u32, i32)>,
    /// What the simulation supplies for a target search (`ai_view.rs`); None: the combat
    /// code's search finds no target.
    pub ai: Option<crate::ai_view::AiSenses<'a>>,
    /// What the simulation supplies for a cast (`cast_view.rs`); None: the cast's questions
    /// about the area are Left.
    pub casts: Option<crate::cast_view::CastFacts>,
    /// A replay's seed for the next ResolveAttack (a recording's `A` line: the game's rand
    /// seed when it resolved the attack), taken when it starts (`Calls::attack_resolving`).
    pub replay_seed: Option<u32>,
    /// The ResolveAttacks started in this view: the target and rand's seed then.
    pub resolving: Vec<(u32, u32)>,
    /// What the simulation supplies for the attack and combat actions' heads (`heads_view.rs`);
    /// None: their questions about the area are Left.
    pub heads: Option<crate::heads_view::HeadFacts<'a>>,
    /// The area's object ids in the area's order, which the sanctuary walks
    /// None: the view's creatures in the order it holds them (a standalone view has no area).
    pub area_order: Option<Vec<u32>>,
    /// The doors the attack code may meet as targets, by id (`set_breakables`): what the
    /// simulation hands over and takes back; the hardness
    /// effect only for the doors it names (an attack's target).
    pub breakables: HashMap<u32, crate::breakable::Breakable>,
    /// Each door's hardness effect: the handle of the loose effect CSWSDoor::PostProcess's
    /// ApplyEffect would have left in the door's list (DoDamageResistance reads it there).
    pub hardness_effects: HashMap<u32, (ObjectId, u32)>,
    /// What round 13 of the effect handlers asks of the area and the inventories (`spawn_view.rs`);
    /// None: those plans are Left.
    pub spawns: Option<crate::spawn_view::SpawnFacts<'a>>,
    /// Head action kind of each creature's server object action queue (`m_lQueuedActions`),
    /// populated by `tsl-sim` for `EndCombatRound` (`1` = `MOVE_TO_POINT`) and `IncrementTimer`
    /// (`0xf` = `CAST_SPELL`).
    pub queued_action_heads: HashMap<u32, u32>,
}

/// CSWInventory::GetSlot's slots: bits 0-10 and 14-19.
fn slot_exists(slot: u32) -> bool {
    slot.is_power_of_two() && matches!(slot.trailing_zeros(), 0..=10 | 14..=19)
}

impl<'a> RulesView<'a> {
    pub fn new(tables: &'a RuleTables, creatures: Vec<&'a Creature>, server: RulesServer) -> RulesView<'a> {
        RulesView { tables, creatures: creatures.into_iter().map(Held::Shared).collect(), server, writes: RuleWrites::default(), loose: Vec::new(), answer_unmodelled: false, instant_handlers: true, death_handler: true, round_end_lifted: true, state_handlers: true, area_effects: false, small_handlers: true, combat: Default::default(), reputations: Vec::new(), ai: None, casts: None, replay_seed: None, resolving: Vec::new(), heads: None, area_order: None, spawns: None, breakables: HashMap::new(), hardness_effects: HashMap::new(), queued_action_heads: HashMap::new() }
    }

    /// A view that changes its creatures (effects applied and removed).
    pub fn new_mut(tables: &'a RuleTables, creatures: Vec<&'a mut Creature>, server: RulesServer) -> RulesView<'a> {
        RulesView { tables, creatures: creatures.into_iter().map(Held::Owned).collect(), server, writes: RuleWrites::default(), loose: Vec::new(), answer_unmodelled: false, instant_handlers: true, death_handler: true, round_end_lifted: true, state_handlers: true, area_effects: false, small_handlers: true, combat: Default::default(), reputations: Vec::new(), ai: None, casts: None, replay_seed: None, resolving: Vec::new(), heads: None, area_order: None, spawns: None, breakables: HashMap::new(), hardness_effects: HashMap::new(), queued_action_heads: HashMap::new() }
    }

    /// The doors an attack may be made on (`Breakable`): each with the hardness effect
    /// CSWSDoor::PostProcess leaves on it.
    pub fn set_breakables(&mut self, doors: Vec<(u32, crate::breakable::Breakable)>, with_hardness: &[u32]) {
        for (id, door) in doors {
            if with_hardness.contains(&id)
                && let Some(effect) = door.hardness_effect(0xd00d_0000_0000_0000 | id as u64)
            {
                let handle = self.add_loose(effect);
                self.hardness_effects.insert(id, handle);
            }
            self.breakables.insert(id, door);
        }
    }

    /// The door with this id, when it is one the view was given.
    pub fn breakable(&self, id: u32) -> Option<&crate::breakable::Breakable> {
        self.breakables.get(&id)
    }

    /// An unmodelled handler's answer where `answer_unmodelled`: instant damage, heal and link
    /// (38-40; only reached with `instant_handlers` off) aren't kept, the rest are; removals take
    /// the effect off. `TSL_EFFECT_LEFT` set: the types left or answered here, on stderr (what
    /// is still the game's handler).
    fn unmodelled(&self, kind: u16, apply: bool) -> Answer<u32> {
        let trace = std::env::var_os("TSL_EFFECT_LEFT").is_some();
        if !self.answer_unmodelled {
            if trace {
                eprintln!("effect left: type {kind} apply {apply}");
            }
            return Err(Left);
        }
        if trace {
            eprintln!("effect answered unmodelled: type {kind} apply {apply}");
        }
        Ok(if apply { matches!(kind, 38..=40) as u32 } else { 1 })
    }

    /// One creature alone (a loader's view of what it's loading).
    pub fn of(tables: &'a RuleTables, creature: &'a Creature, server: RulesServer) -> RulesView<'a> {
        RulesView::new(tables, vec![creature], server)
    }

    pub fn creature(&self, id: ObjectId) -> Option<&Creature> {
        self.creatures.iter().map(|c| &**c).find(|c| c.object.id == id)
    }

    /// The creature a handle names (handles come from this view: it's there).
    pub(crate) fn c(&self, id: ObjectId) -> &Creature {
        self.creature(id).expect("a handle of this view")
    }

    /// The creature a handle names, mutably, when owned by this view.
    pub(crate) fn c_mut_opt(&mut self, id: ObjectId) -> Option<&mut Creature> {
        for c in self.creatures.iter_mut() {
            if let Held::Owned(c) = c
                && c.object.id == id
            {
                return Some(c);
            }
        }
        None
    }

    /// The same, to change (a view made with `new_mut`).
    pub(crate) fn c_mut(&mut self, id: ObjectId) -> &mut Creature {
        self.c_mut_opt(id).expect("a creature of this view, held to change")
    }

    pub(crate) fn item(&self, r: ItemRef) -> &Item {
        &self.c(r.owner).equipment[r.index as usize].1
    }

    /// The effect a handle names: in its creature's list, loose, or (moved since) another's.
    pub(crate) fn effect_of(&self, e: (ObjectId, u32)) -> &Effect {
        let key = e.1;
        if let Some(c) = self.creature(e.0)
            && let Some(x) = c.effects.iter().find(|x| x.key == key)
        {
            return x;
        }
        self.loose
            .iter()
            .find(|x| x.key == key)
            .or_else(|| self.creatures.iter().flat_map(|c| c.effects.iter()).find(|x| x.key == key))
            .expect("an effect of this view")
    }

    pub(crate) fn effect_mut(&mut self, e: (ObjectId, u32)) -> &mut Effect {
        let key = e.1;
        if let Some(i) = self.loose.iter().position(|x| x.key == key) {
            return &mut self.loose[i];
        }
        for c in self.creatures.iter_mut() {
            if let Held::Owned(c) = c
                && let Some(x) = c.effects.iter_mut().find(|x| x.key == key)
            {
                return x;
            }
        }
        panic!("an effect of this view, held to change")
    }

    pub(crate) fn property_of(&self, p: (ItemRef, u8, u16)) -> &ItemProperty {
        &self.item(p.0).properties[p.1 as usize & 1][p.2 as usize]
    }

    /// An effect made to be applied (ApplyEffect's argument): its handle.
    pub fn add_loose(&mut self, effect: GameEffect) -> (ObjectId, u32) {
        let e = Effect::of(effect);
        let key = e.key;
        self.loose.push(e);
        (INVALID, key)
    }
}

/// An ability's place in tsl-world's `abilities` (ABILITIES order: Str, Dex, Int, Wis, Con, Cha).
fn read_order(ability: Ability) -> usize {
    match ability {
        Ability::Str => 0,
        Ability::Dex => 1,
        Ability::Int => 2,
        Ability::Wis => 3,
        Ability::Con => 4,
        Ability::Cha => 5,
    }
}

/// UpdateEffectPtrs' field for a kind of effect.
fn ptr_index(group: EffectGroup) -> usize {
    let at = match group {
        EffectGroup::ArmorClass => 0x13a,
        EffectGroup::Attack => 0x13c,
        EffectGroup::Reduction => 0x13e,
        EffectGroup::Resistance => 0x140,
        EffectGroup::Damage => 0x142,
        EffectGroup::Invisibility => 0x14c,
        EffectGroup::Ability => 0x150,
        EffectGroup::Skill => 0x164,
        EffectGroup::Save => 0x166,
        EffectGroup::Immunity => 0x16a,
        EffectGroup::ElementalShield => 0x162,
        EffectGroup::ForceImmunity => 0x160,
    };
    EFFECT_PTRS.iter().position(|p| p.1 == at).expect("a field UpdateEffectPtrs keeps")
}

impl Handles for RulesView<'_> {
    type Stats = ObjectId;
    type Creature = ObjectId;
    type Object = ObjectId;
    type Item = ItemRef;
    type Inventory = ObjectId;
    type BaseItem = u32;
    type Class = u8;
    type Spell = i32;
    type Feat = u16;
    type Effect = (ObjectId, u32);
    type Round = ObjectId;
    type Attack = (ObjectId, u8);
    type Property = (ItemRef, u8, u16);
    type LevelRecord = (ObjectId, u16);
    type Visible = (ObjectId, u16);
    type Placeable = ObjectId;
}

impl Tables for RulesView<'_> {
    fn rules(&self) -> Answer<()> {
        Ok(())
    }
    fn feat_count(&self) -> Answer<u16> {
        Ok(self.tables.feat_count())
    }
    fn feat_entry(&self, id: u16) -> u16 {
        id
    }
    fn feat_defined(&self, feat: u16) -> bool {
        self.tables.feats.get(feat as usize).is_some_and(|f| f.defined)
    }
    fn feat_uses_per_day(&self, feat: u16) -> u8 {
        self.tables.feats.get(feat as usize).map_or(0, |f| f.uses_per_day)
    }
    fn race_count(&self) -> Answer<u8> {
        Ok(self.tables.races.len() as u8)
    }
    fn skill_count(&self) -> Answer<u8> {
        Ok(self.tables.skills.len() as u8)
    }
    fn class(&self, id: u8) -> Answer<Option<u8>> {
        Ok(((id as usize) < self.tables.classes.len()).then_some(id))
    }
    fn race_adjustment(&self, race: u16, ability: Ability) -> Answer<i8> {
        Ok(self.tables.races.get(race as usize).map_or(0, |r| r.adjustments[ability.index() as usize]))
    }
    fn skill_key_ability(&self, skill: u16) -> Answer<Option<i32>> {
        Ok(self.tables.skills.get(skill as usize).map(|s| s.key_ability))
    }
    fn skill_flags(&self, skill: u16) -> Answer<Option<u32>> {
        Ok(self.tables.skills.get(skill as usize).map(|s| s.flags))
    }
    fn spell(&self, id: i32) -> Option<i32> {
        (id >= 0 && (id as usize) < self.tables.spells.len()).then_some(id)
    }
    fn spell_force_cost(&self, spell: i32) -> u8 {
        self.tables.spells[spell as usize].force_cost
    }
    fn spell_side(&self, spell: i32) -> i8 {
        self.tables.spells[spell as usize].side
    }
    fn spell_user_type(&self, spell: i32) -> u8 {
        self.tables.spells[spell as usize].user_type
    }
    fn force_adjust(&self, row: i32, light: bool) -> Answer<f32> {
        let table = self.tables.force_adjust.as_ref().need()?;
        Ok(table.float_entry_at(row, self.tables.force_adjust_columns[if light { 0 } else { 1 }]).0)
    }
    /// Past the table's 51 levels the game reads CSWRules' next fields: never enough here.
    fn experience_for_level(&self, level: u8) -> Answer<u32> {
        Ok(self.tables.experience.get(level as usize).copied().unwrap_or(u32::MAX))
    }
    /// The byte at level × 6 + option of the 30, unchecked as the game reads it (past them it
    /// reads CSWRules' next fields: 0 here).
    fn difficulty_option(&self, option: u32, level: u32) -> Answer<u8> {
        let at = level.wrapping_mul(6).wrapping_add(option) as usize;
        Ok(self.tables.difficulty.as_flattened().get(at).copied().unwrap_or(0))
    }
    fn autobalance(&self, set: u8, column: &[u8]) -> Answer<f32> {
        Ok(self.tables.autobalance.as_ref().need()?.float_entry(set as i32, column).0)
    }
    fn class_table_byte(&self, class: u8, table: ClassTable, level: u8) -> u8 {
        let c = &self.tables.classes[class as usize];
        let t = match table {
            ClassTable::Attack => &c.attack,
            ClassTable::Fort => &c.fort,
            ClassTable::Will => &c.will,
            ClassTable::Reflex => &c.reflex,
            ClassTable::SpellGain => &c.spell_gain,
            ClassTable::SpellKnown => &c.spell_known,
        };
        t.get(level as usize).copied().unwrap_or(0)
    }
    /// Levels 51-60 read past the game's 51-byte table: 0 here.
    fn class_natural_ac(&self, class: u8, level: u8) -> Option<i8> {
        let table = self.tables.classes[class as usize].natural_ac.as_ref()?;
        Some(table.get(level as usize).copied().unwrap_or(0))
    }
    fn class_skill_count(&self, class: u8) -> u16 {
        self.tables.classes[class as usize].skills.len() as u16
    }
    fn class_skill(&self, class: u8, i: u16) -> u16 {
        self.tables.classes[class as usize].skills[i as usize].skill
    }
    fn class_skill_value(&self, class: u8, i: u16) -> u32 {
        self.tables.classes[class as usize].skills[i as usize].value as u32
    }
}

impl CreatureStats for RulesView<'_> {
    fn stats_creature(&self, s: ObjectId) -> Option<ObjectId> {
        Some(s)
    }
    fn is_pc(&self, s: ObjectId) -> i32 {
        self.c(s).stats.is_pc as i32
    }
    fn experience(&self, s: ObjectId) -> u32 {
        self.c(s).stats.experience
    }
    fn class_count(&self, s: ObjectId) -> u8 {
        self.c(s).stats.rules.class_count
    }
    fn slot_class(&self, s: ObjectId, slot: u8) -> u8 {
        self.c(s).stats.rules.classes.get(slot as usize).map_or(0xff, |c| c.class)
    }
    fn slot_level(&self, s: ObjectId, slot: u8) -> u8 {
        self.c(s).stats.rules.classes.get(slot as usize).map_or(0, |c| c.level)
    }
    fn slot_drained(&self, s: ObjectId, slot: u8) -> u8 {
        self.c(s).stats.rules.classes.get(slot as usize).map_or(0, |c| c.drained)
    }
    fn known_count(&self, s: ObjectId, slot: u8, kind: u8) -> u16 {
        self.c(s).stats.rules.classes.get(slot as usize).and_then(|c| c.known.get(kind as usize)).map_or(0, |k| k.len() as u16)
    }
    fn known(&self, s: ObjectId, slot: u8, kind: u8, i: u16) -> i32 {
        self.c(s).stats.rules.classes[slot as usize].known[kind as usize][i as usize]
    }
    fn race(&self, s: ObjectId) -> u16 {
        self.c(s).stats.race
    }
    fn ability_base(&self, s: ObjectId, ability: Ability) -> u8 {
        self.c(s).stats.abilities[read_order(ability)]
    }
    fn ability_modifier(&self, s: ObjectId, ability: Ability) -> i8 {
        let cached = self.c(s).stats.rules.ability_modifiers[ability.index() as usize];
        let has_balance = ability == Ability::Cha && self.balance_charisma_bonus(s) != 0;
        let has_prestige = self.undivided_prestige_ability_bonus(s, ability) != 0;
        if has_balance || has_prestige {
            if let Ok(score) = tsl_rules::stats::ability_score(self, s, ability) {
                return tsl_rules::tables::stat_modifier(score) as i8;
            }
        }
        cached
    }
    fn balance_charisma_bonus(&self, s: ObjectId) -> i32 {
        match self.server.balance_cha_bonus {
            Some((id, bonus)) if id == s.0 => {
                let st = &self.c(s).stats;
                // Defense-in-depth: never apply Undivided CHA to droids (`race == 5`) or outside
                // the tight `40..=60` equilibrium band, and strictly preserve the `+3 CHA` Base cap!
                if st.race == 5
                    || st.good_evil < UNDIVIDED_BALANCE_WINDOW_MIN
                    || st.good_evil > UNDIVIDED_BALANCE_WINDOW_MAX
                {
                    return 0;
                }
                i32::from(bonus.min(UNDIVIDED_BALANCE_CHA_CAP))
            }
            _ => 0,
        }
    }
    fn undivided_prestige_ability_bonus(&self, s: ObjectId, ability: Ability) -> i32 {
        match self.server.undivided_prestige_bonus {
            Some((id, int_b, wis_b, cha_b)) if id == s.0 => match ability {
                Ability::Int => i32::from(int_b),
                Ability::Wis => i32::from(wis_b),
                Ability::Cha => i32::from(cha_b),
                _ => 0,
            },
            _ => 0,
        }
    }
    fn ac_part(&self, s: ObjectId, part: AcPart) -> i8 {
        let st = &self.c(s).stats;
        match part {
            AcPart::NaturalAc => st.natural_ac as i8,
            _ => st.rules.ac_parts[part.offset() - 0xfa],
        }
    }
    fn fixed_attack_bonus(&self, s: ObjectId) -> u8 {
        self.c(s).stats.rules.fixed_attack_bonus
    }
    fn flat_damage_bonus(&self, s: ObjectId) -> i8 {
        self.c(s).stats.fury_damage_bonus as i8
    }
    fn combat_info_byte(&self, s: ObjectId, i: u8) -> u8 {
        self.c(s).stats.rules.combat_info.get(i as usize).copied().unwrap_or(0)
    }
    fn base_max_force_points(&self, s: ObjectId) -> i16 {
        self.c(s).stats.force_points as i16
    }
    fn force_points(&self, s: ObjectId) -> i16 {
        self.c(s).stats.rules.current_force_points
    }
    fn force_points_bonus(&self, s: ObjectId) -> u16 {
        self.c(s).stats.rules.force_points_bonus
    }
    fn first_effect(&self, s: ObjectId, group: EffectGroup) -> u16 {
        self.c(s).stats.rules.effect_ptrs[ptr_index(group)]
    }
    fn spell_like_count(&self, s: ObjectId) -> Option<i32> {
        Some(self.c(s).stats.rules.spell_like.len() as i32)
    }
    fn spell_like(&self, s: ObjectId, i: usize) -> SpellLike {
        self.c(s).stats.rules.spell_like[i]
    }
    fn has_skill_ranks(&self, _s: ObjectId) -> bool {
        true
    }
    fn skill_rank(&self, s: ObjectId, skill: u8) -> i8 {
        self.c(s).stats.rules.skill_ranks.get(skill as usize).copied().unwrap_or(0)
    }
    fn armor_check_penalty(&self, s: ObjectId, i: u8) -> i8 {
        self.c(s).stats.rules.armor_check[i as usize & 1]
    }
    fn alignment(&self, s: ObjectId) -> i16 {
        self.c(s).stats.good_evil as i16
    }
    fn save_bonus(&self, s: ObjectId, save: Save) -> i8 {
        let st = &self.c(s).stats;
        (match save {
            Save::Fort => st.fort_bonus,
            Save::Will => st.will_bonus,
            Save::Reflex => st.ref_bonus,
        }) as i8
    }
    fn feat_list_len(&self, s: ObjectId, list: FeatList) -> i32 {
        let r = &self.c(s).stats.rules;
        (match list {
            FeatList::Feats => r.feats.len(),
            FeatList::BonusFeats => r.bonus_feats.len(),
        }) as i32
    }
    fn feat_list_at(&self, s: ObjectId, list: FeatList, i: usize) -> u16 {
        let r = &self.c(s).stats.rules;
        match list {
            FeatList::Feats => r.feats[i],
            FeatList::BonusFeats => r.bonus_feats[i],
        }
    }
    fn feat_use_count(&self, s: ObjectId) -> i32 {
        self.c(s).stats.rules.feat_uses.len() as i32
    }
    fn feat_use_feat(&self, s: ObjectId, i: usize) -> u16 {
        self.c(s).stats.rules.feat_uses[i].feat
    }
    fn feat_use_used(&self, s: ObjectId, i: usize) -> u8 {
        self.c(s).stats.rules.feat_uses[i].used
    }
    fn level_record_count(&self, s: ObjectId) -> i32 {
        self.c(s).stats.rules.level_stats.len() as i32
    }
    fn level_record(&self, s: ObjectId, i: usize) -> Option<(ObjectId, u16)> {
        (i < self.c(s).stats.rules.level_stats.len()).then_some((s, i as u16))
    }
    fn level_record_hit_points(&self, r: (ObjectId, u16)) -> u8 {
        self.c(r.0).stats.rules.level_stats[r.1 as usize].hit_die
    }
    fn level_record_force_points(&self, r: (ObjectId, u16)) -> u8 {
        self.c(r.0).stats.rules.level_stats[r.1 as usize].force
    }
}

impl Creatures for RulesView<'_> {
    fn creature_stats(&self, c: ObjectId) -> Option<ObjectId> {
        Some(c)
    }
    fn creature_id(&self, c: ObjectId) -> u32 {
        c.0
    }
    fn creature_object(&self, c: ObjectId) -> Answer<Option<ObjectId>> {
        Ok(Some(c))
    }
    fn position(&self, c: ObjectId) -> [f32; 3] {
        self.c(c).object.position.map(f32::from_bits)
    }
    fn base_max_hit_points(&self, c: ObjectId) -> i16 {
        self.c(c).object.max_hp as i16
    }
    /// CSWSObject::GetCurrentHitPoints(0): current plus bonus, as a short.
    fn current_hit_points(&self, c: ObjectId) -> Answer<i16> {
        let o = &self.c(c).object;
        Ok((o.current_hp as u16).wrapping_add(o.bonus_hp as u16) as i16)
    }
    fn dead(&self, c: ObjectId) -> Answer<bool> {
        if self.c(c).party_member != 0 {
            return Ok(false);
        }
        Ok(self.current_hit_points(c)? <= 0)
    }
    fn own_max_hit_points(&self, _c: ObjectId) -> bool {
        true
    }
    fn effect_count(&self, c: ObjectId) -> i32 {
        self.c(c).effects.len() as i32
    }
    fn effect(&self, c: ObjectId, i: usize) -> (ObjectId, u32) {
        (c, self.c(c).effects[i].key)
    }
    fn multiplier_set(&self, c: ObjectId) -> u8 {
        self.c(c).multiplier_set
    }
    fn level_at_spawn(&self, c: ObjectId) -> u8 {
        self.c(c).pc_level_at_spawn
    }
    fn stance(&self, c: ObjectId) -> u8 {
        let cr = self.c(c);
        let explicit = cr.field(0x1055, 1) as u8;
        if explicit != 0 {
            return explicit;
        }
        match cr.stats.rules.fury_rank {
            7..=9 => (cr.stats.rules.fury_rank - 6) as u8,
            1..=3 => cr.stats.rules.fury_rank as u8,
            _ => 0,
        }
    }
    fn size(&self, c: ObjectId) -> i32 {
        self.c(c).creature_size as i32
    }
    fn attack_target(&self, c: ObjectId) -> u32 {
        self.c(c).field(0x0548, 4)
    }
    fn attempted_attack_target(&self, c: ObjectId) -> u32 {
        self.c(c).field(0x0550, 4)
    }
    /// Effects set it (see invisible, ...); equipping too, not modelled.
    fn sight_and_armor_flags(&self, c: ObjectId) -> u8 {
        self.c(c).effect_fields.vision
    }
    fn held_state(&self, c: ObjectId) -> u8 {
        self.c(c).effect_fields.held
    }
    fn visible_entry(&self, c: ObjectId, id: u32) -> Answer<Option<(ObjectId, u16)>> {
        Ok(self.c(c).perception.iter().position(|p| p.id == id).map(|i| (c, i as u16)))
    }
    fn visible_seen(&self, v: (ObjectId, u16)) -> bool {
        self.c(v.0).perception.get(v.1 as usize).is_some_and(|p| p.flags & 1 != 0)
    }
    fn combat_round(&self, c: ObjectId) -> Option<ObjectId> {
        Some(c)
    }
    fn dying(&self, c: ObjectId) -> i32 {
        let cr = self.c(c);
        i32::from(
            cr.field(0x10e8, 4) != 0
                || cr.party_member != 0
                || cr.player_created != 0
                || (c.0 != INVALID.0 && (c.0 == self.server.player || self.server.party.contains(&c.0))),
        )
    }
    /// 0xff as constructed (0 would be total defense).
    fn state_flag(&self, c: ObjectId) -> u8 {
        self.c(c).field(0x1054, 1) as u8
    }
    fn active_form(&self, c: ObjectId) -> i32 {
        self.c(c).current_form as i32
    }
    fn inventory(&self, c: ObjectId) -> Option<ObjectId> {
        Some(c)
    }
    fn party_member(&self, c: ObjectId) -> i32 {
        self.c(c).party_member as i32
    }
    fn force_points_bonus_max(&self, c: ObjectId) -> i32 {
        self.c(c).bonus_force_points as i32
    }
    fn conversation(&self, _c: ObjectId) -> u32 {
        INVALID.0
    }
    /// Alignment zones aren't modelled.
    fn area_has_alignment_zones(&self, _c: ObjectId) -> Answer<bool> {
        Ok(false)
    }
    fn object_creature(&self, o: ObjectId) -> Answer<Option<ObjectId>> {
        Ok(self.creature(o).map(|_| o))
    }
    fn effect_type(&self, e: (ObjectId, u32)) -> u16 {
        self.effect_of(e).kind
    }
    fn effect_creator(&self, e: (ObjectId, u32)) -> u32 {
        self.effect_of(e).creator
    }
    fn effect_spell(&self, e: (ObjectId, u32)) -> i32 {
        self.effect_of(e).spell
    }
    fn effect_int(&self, e: (ObjectId, u32), n: usize) -> i32 {
        self.effect_of(e).int(n)
    }
}

impl Items for RulesView<'_> {
    fn item_in_slot(&self, inventory: ObjectId, slot: u32) -> Answer<Option<ItemRef>> {
        if !slot_exists(slot) {
            return Ok(None);
        }
        // The last item equipped in a slot is the one there (an equip replaces the item before).
        let c = self.c(inventory);
        Ok(c.equipment.iter().rposition(|(s, _)| *s == slot).map(|i| ItemRef { owner: inventory, index: i as u16 }))
    }
    fn item_base(&self, item: ItemRef) -> Answer<Option<u32>> {
        let base = self.item(item).base_item as i32;
        Ok((base >= 0 && (base as usize) < self.tables.base_items.len()).then_some(base as u32))
    }
    fn item_base_type(&self, item: ItemRef) -> i32 {
        self.item(item).base_item as i32
    }
    fn item_id(&self, item: ItemRef) -> u32 {
        self.item(item).object.id.0
    }
    /// : the DEXBonusMax the item's properties added when it was equipped.
    fn item_dex_bonus(&self, item: ItemRef) -> i32 {
        self.item(item).equipped_fields.dex_bonus
    }
    /// (0: RapidShotBonus) and (1: SniperBonus), set by their properties when
    /// the item was equipped.
    fn item_special(&self, item: ItemRef, which: u8) -> i32 {
        let f = &self.item(item).equipped_fields;
        (if which == 0 { f.rapid_shot } else { f.sniper }) as i32
    }
    fn item_upgrades(&self, item: ItemRef) -> u32 {
        self.item(item).upgrades
    }
    fn property_count(&self, item: ItemRef, list: u8) -> i32 {
        self.item(item).properties[list as usize & 1].len() as i32
    }
    fn property(&self, item: ItemRef, list: u8, i: usize) -> (ItemRef, u8, u16) {
        (item, list, i as u16)
    }
    fn property_type(&self, p: (ItemRef, u8, u16)) -> u16 {
        self.property_of(p).kind
    }
    fn property_subtype(&self, p: (ItemRef, u8, u16)) -> u16 {
        self.property_of(p).subtype
    }
    fn property_value(&self, p: (ItemRef, u8, u16)) -> u16 {
        self.property_of(p).cost_value
    }
    fn property_upgrade_slot(&self, p: (ItemRef, u8, u16)) -> u8 {
        self.property_of(p).upgrade_type
    }
    fn base_field(&self, b: u32, field: BaseItemField) -> u32 {
        let d = &self.tables.base_items[b as usize];
        match field {
            BaseItemField::WieldType => d.wield as u32,
            BaseItemField::TwoWeapon => d.weapon_type as u32,
            BaseItemField::DamageFlags => d.damage_flags,
            BaseItemField::IsArmor => d.model_type as u32,
            BaseItemField::Ranged => d.ranged as u32,
            BaseItemField::Size => d.size as u32,
            BaseItemField::NumDice => d.num_dice as u32,
            BaseItemField::DieToRoll => d.die as u32,
            BaseItemField::CriticalThreat => d.critical_threat as u32,
            BaseItemField::CriticalMultiplier => d.critical_multiplier as u32,
            BaseItemField::ArmorClass => d.base_ac as u32,
            BaseItemField::AmmunitionType => d.ammunition_type as u32,
            BaseItemField::ItemType => d.item_type as u32,
            BaseItemField::MaxDex => d.dex_bonus as u32,
            BaseItemField::SpecializationFeat => d.specialization_feat as u32,
            BaseItemField::FocusFeat => d.focus_feat as u32,
        }
    }
}

impl RulesView<'_> {
    /// The creature to change, when the view holds it to change (else None: the write is only
    /// recorded).
    pub(crate) fn owned(&mut self, id: ObjectId) -> Option<&mut Creature> {
        for c in self.creatures.iter_mut() {
            if let Held::Owned(c) = c
                && c.object.id == id
            {
                return Some(c);
            }
        }
        None
    }
}

impl CombatRounds for RulesView<'_> {
    fn round_creature(&self, r: ObjectId) -> Option<ObjectId> {
        Some(r)
    }
    fn round_field(&self, r: ObjectId, field: RoundField) -> u32 {
        self.c(r).combat_round.field(field)
    }
    fn attack(&self, r: ObjectId, i: u8) -> (ObjectId, u8) {
        (r, i)
    }
    fn attack_kind(&self, a: (ObjectId, u8)) -> u8 {
        self.c(a.0).combat_round.attack_kind(a.1)
    }
    fn attack_ranged(&self, a: (ObjectId, u8)) -> i32 {
        self.c(a.0).combat_round.attack_ranged(a.1)
    }
    fn attack_special(&self, a: (ObjectId, u8)) -> u16 {
        self.c(a.0).combat_round.attack_special(a.1)
    }
    fn note(&self, a: (ObjectId, u8), note: Note) -> u8 {
        self.c(a.0).combat_round.note(a.1, note) as u8
    }
    /// Recorded in `writes`, and made in the round's bytes when the creature is held to change
    /// (the combat code reads notes back as it goes).
    fn set_note(&mut self, a: (ObjectId, u8), note: Note, value: u32) {
        let value = if note.width() == 4 { value } else { value & 0xff };
        self.writes.notes.push((a.0, a.1, note, value));
        if let Some(c) = self.owned(a.0) {
            c.combat_round.set_note(a.1, note, value);
        }
    }
    fn set_offhand_attacks(&mut self, r: ObjectId, value: u32) {
        self.writes.offhand_attacks.push((r, value));
        if let Some(c) = self.owned(r) {
            c.combat_round.set(0xae8, 4, value);
        }
    }
}

impl Server for RulesView<'_> {
    fn creature_by_id(&self, id: u32) -> Answer<Option<ObjectId>> {
        Ok(self.creature(ObjectId(id)).map(|c| c.object.id))
    }
    fn item_by_id(&self, id: u32) -> Answer<Option<ItemRef>> {
        for c in self.creatures.iter().map(|c| &**c) {
            if let Some(i) = c.equipment.iter().position(|(_, item)| item.object.id.0 == id) {
                return Ok(Some(ItemRef { owner: c.object.id, index: i as u16 }));
            }
        }
        Ok(None)
    }
    fn placeable_by_id(&self, id: u32) -> Answer<Option<ObjectId>> {
        Ok(self.breakable(id).filter(|d| d.kind == crate::breakable::TYPE_PLACEABLE).map(|_| ObjectId(id)))
    }
    fn placeable_skill_bonus(&self, _p: ObjectId) -> i32 {
        0
    }
    fn pc_level(&self) -> Answer<i32> {
        self.server.pc_level.need()
    }
    fn played_npc(&self) -> Answer<i32> {
        Ok(self.server.played_npc)
    }
    fn party_count(&self) -> Answer<i32> {
        Ok(self.server.party.len() as i32)
    }
    fn party_member_npc(&self, i: usize) -> u32 {
        self.server.party.get(i).copied().unwrap_or(0)
    }
    fn npc_available(&self, npc: u32) -> u32 {
        self.server.npc_available.get(npc as usize).copied().unwrap_or(0)
    }
    fn npc_object(&self, npc: u32) -> u32 {
        self.server.npc_objects.get(npc as usize).copied().unwrap_or(INVALID.0)
    }
    fn client_party_count(&self) -> Answer<i32> {
        Ok(self.server.client_party.len() as i32)
    }
    fn client_party_id(&self, i: usize) -> u32 {
        self.server.client_party.get(i).copied().unwrap_or(INVALID.0)
    }
    fn client_party_creature(&self, i: usize) -> Answer<ObjectId> {
        let id = ObjectId(self.client_party_id(i));
        self.creature(id).map(|c| c.object.id).ok_or(Left)
    }
    fn max_level(&self) -> Answer<i32> {
        Ok(self.server.max_level)
    }
    fn difficulty_level(&self) -> Answer<u32> {
        Ok(self.server.server_difficulty_level)
    }
    fn combat_debug_log(&self) -> bool {
        false
    }
    /// No achievements here: GetSkillRank answers every rank.
    fn skill_achievement_unlocked(&self) -> bool {
        true
    }
    fn rand_seed(&self) -> Answer<u32> {
        Ok(self.server.rand_seed)
    }
    fn set_rand_seed(&mut self, seed: u32) {
        self.server.rand_seed = seed;
    }
}

// --- effects ----------------------------------------------------------------------------------

impl Effects for RulesView<'_> {
    fn effect_id(&self, e: (ObjectId, u32)) -> u64 {
        self.effect_of(e).id
    }
    fn effect_subtype(&self, e: (ObjectId, u32)) -> u16 {
        self.effect_of(e).subtype
    }
    fn effect_duration(&self, e: (ObjectId, u32)) -> u32 {
        self.effect_of(e).duration
    }
    fn effect_with_id(&self, e: (ObjectId, u32)) -> u32 {
        self.effect_of(e).with_id
    }
    fn effect_integer(&self, e: (ObjectId, u32), i: usize) -> Answer<i32> {
        self.effect_of(e).data.int(i).need()
    }
    fn set_effect_integer(&mut self, e: (ObjectId, u32), i: usize, value: i32) {
        self.effect_mut(e).data.set_int(i, value);
    }
    fn set_effect_flag_88(&mut self, e: (ObjectId, u32), value: u32) {
        self.effect_mut(e).flag_88 = value;
    }
    fn effect_expiry(&self, e: (ObjectId, u32)) -> [u32; 2] {
        self.effect_of(e).expiry
    }
    fn set_effect_expiry(&mut self, e: (ObjectId, u32), expiry: [u32; 2]) {
        self.effect_mut(e).expiry = expiry;
    }

    fn object_of(&self, c: ObjectId) -> ObjectId {
        c
    }
    fn object_id(&self, o: ObjectId) -> u32 {
        o.0
    }
    fn object_plot(&self, o: ObjectId) -> i32 {
        self.creature(o).map_or_else(|| self.breakable(o.0).map_or(0, |d| d.plot as i32), |c| c.object.plot as i32)
    }
    /// Whether `o` is a creature held in this view (guards against destroyed/non-creature IDs).
    fn object_is_creature(&self, o: ObjectId) -> bool {
        self.creature(o).is_some()
    }
    fn object_effects(&self, o: ObjectId) -> Answer<Vec<(ObjectId, u32)>> {
        let Some(c) = self.creature(o) else { return Err(Left) };
        Ok(c.effects.iter().map(|e| (o, e.key)).collect())
    }
    fn object_flag_214(&self, o: ObjectId) -> u32 {
        self.creature(o).map_or(0, |c| c.effect_fields.flag_214)
    }
    fn only_visuals(&self, o: ObjectId) -> u32 {
        self.creature(o).map_or(0, |c| c.effect_fields.only_visuals)
    }
    fn set_only_visuals(&mut self, o: ObjectId, value: u32) {
        if let Some(c) = self.c_mut_opt(o) {
            c.effect_fields.only_visuals = value;
        }
    }
    /// A creature's are CSWSObject's, and it always has them.
    fn damage_immunities_native(&self, _o: ObjectId) -> bool {
        true
    }
    fn damage_immunity_by_flags_native(&self, _o: ObjectId) -> bool {
        true
    }
    fn damage_immunity_raw(&self, o: ObjectId, bit: u8) -> i8 {
        self.creature(o).and_then(|c| c.effect_fields.damage_immunities.get(bit as usize).copied()).unwrap_or(0)
    }
    fn set_damage_immunity_raw(&mut self, o: ObjectId, bit: u8, value: u8) {
        if let Some(c) = self.c_mut_opt(o)
            && let Some(b) = c.effect_fields.damage_immunities.get_mut(bit as usize)
        {
            *b = value as i8;
        }
    }

    fn creature_effect_field(&self, c: ObjectId, f: CreatureEffectField) -> u32 {
        let Some(cr) = self.creature(c) else { return 0 };
        let x = &cr.effect_fields;
        match f {
            CreatureEffectField::BonusHitPoints => cr.object.bonus_hp,
            CreatureEffectField::CombatDirty => x.combat_dirty,
            CreatureEffectField::Silenced => x.silenced,
            CreatureEffectField::Hasted => x.hasted,
            CreatureEffectField::Slowed => x.slowed,
            CreatureEffectField::AssuredHit => x.assured_hit,
            CreatureEffectField::DeflectionHasAmount => x.deflection_has_amount,
            CreatureEffectField::AssuredDeflection => x.assured_deflection,
            CreatureEffectField::Flag53 => x.flag_53,
            CreatureEffectField::Flag59 => x.flag_59,
            CreatureEffectField::Vision => x.vision as u32,
            CreatureEffectField::Poisoned => x.poisoned,
            CreatureEffectField::Diseased => x.diseased,
            CreatureEffectField::AiState => x.ai_state as u32,
            CreatureEffectField::LightsaberThrow => x.lightsaber_throw,
            CreatureEffectField::MovementRate => x.movement_rate,
            CreatureEffectField::Byte58 => x.byte_58 as u32,
            CreatureEffectField::Flag98 => x.flag_98,
        }
    }
    fn set_creature_effect_field(&mut self, c: ObjectId, f: CreatureEffectField, v: u32) {
        let Some(cr) = self.c_mut_opt(c) else { return };
        let x = &mut cr.effect_fields;
        match f {
            CreatureEffectField::BonusHitPoints => cr.object.bonus_hp = v,
            CreatureEffectField::CombatDirty => x.combat_dirty = v,
            CreatureEffectField::Silenced => x.silenced = v,
            CreatureEffectField::Hasted => x.hasted = v,
            CreatureEffectField::Slowed => x.slowed = v,
            CreatureEffectField::AssuredHit => x.assured_hit = v,
            CreatureEffectField::DeflectionHasAmount => x.deflection_has_amount = v,
            CreatureEffectField::AssuredDeflection => x.assured_deflection = v,
            CreatureEffectField::Flag53 => x.flag_53 = v,
            CreatureEffectField::Flag59 => x.flag_59 = v,
            CreatureEffectField::Vision => x.vision = v as u8,
            CreatureEffectField::Poisoned => x.poisoned = v,
            CreatureEffectField::Diseased => x.diseased = v,
            CreatureEffectField::AiState => x.ai_state = v as u16,
            CreatureEffectField::LightsaberThrow => x.lightsaber_throw = v,
            CreatureEffectField::MovementRate => x.movement_rate = v,
            CreatureEffectField::Byte58 => x.byte_58 = v as u8,
            CreatureEffectField::Flag98 => x.flag_98 = v,
        }
    }
    fn poison_effect(&self, c: ObjectId) -> u64 {
        self.c(c).effect_fields.poison_effect
    }
    fn set_poison_effect(&mut self, c: ObjectId, id: u64) {
        self.c_mut(c).effect_fields.poison_effect = id;
    }
    fn send_feedback(&mut self, c: ObjectId, message: u32) {
        self.writes.feedback.push((c, message));
    }
    /// CSWSObject's GetCurrentHitPoints(1): the hit points alone, as a short.
    fn current_hit_points_alone(&self, c: ObjectId) -> Answer<i16> {
        Ok(self.c(c).object.current_hp as i16)
    }
    fn min_one_hp(&self, o: ObjectId) -> u32 {
        self.c(o).object.min_one_hp
    }
    fn set_current_hit_points_field(&mut self, o: ObjectId, value: i32) {
        self.c_mut(o).object.current_hp = value as u32;
    }

    fn set_ability_modifier(&mut self, s: ObjectId, ability: Ability, value: i8) {
        self.c_mut(s).stats.rules.ability_modifiers[ability.index() as usize] = value;
    }
    fn slot_spell_uses(&self, s: ObjectId, slot: u8) -> u8 {
        self.c(s).stats.rules.classes.get(slot as usize).map_or(0, |c| c.spell_uses)
    }
    fn set_slot_spell_uses(&mut self, s: ObjectId, slot: u8, value: u8) {
        if let Some(c) = self.c_mut(s).stats.rules.classes.get_mut(slot as usize) {
            c.spell_uses = value;
        }
    }
    fn slot_spell_slots(&self, s: ObjectId, slot: u8) -> u8 {
        self.c(s).stats.rules.classes.get(slot as usize).map_or(0, |c| c.spell_slots)
    }
    fn set_slot_spell_slots(&mut self, s: ObjectId, slot: u8, value: u8) {
        if let Some(c) = self.c_mut(s).stats.rules.classes.get_mut(slot as usize) {
            c.spell_slots = value;
        }
    }

    fn set_ac_part(&mut self, s: ObjectId, part: AcPart, value: i8) {
        let st = &mut self.c_mut(s).stats;
        match part {
            AcPart::NaturalAc => st.natural_ac = value as u8,
            _ => st.rules.ac_parts[part.offset() - 0xfa] = value,
        }
    }
    fn stats_effect_field(&self, s: ObjectId, f: StatsEffectField) -> u32 {
        let st = &self.c(s).stats;
        match f {
            StatsEffectField::EnemyAttackBonus => st.rules.enemy_attack_bonus as u8 as u32,
            StatsEffectField::FuryDamageBonus => st.fury_damage_bonus as u32,
            StatsEffectField::FuryRank => st.rules.fury_rank,
        }
    }
    fn set_stats_effect_field(&mut self, s: ObjectId, f: StatsEffectField, v: u32) {
        let st = &mut self.c_mut(s).stats;
        match f {
            StatsEffectField::EnemyAttackBonus => st.rules.enemy_attack_bonus = v as u8 as i8,
            StatsEffectField::FuryDamageBonus => st.fury_damage_bonus = v as u8,
            StatsEffectField::FuryRank => st.rules.fury_rank = v,
        }
    }
    fn set_force_points(&mut self, s: ObjectId, value: i16) {
        self.c_mut(s).stats.rules.current_force_points = value;
    }
    fn set_force_points_bonus(&mut self, s: ObjectId, value: u16) {
        self.c_mut(s).stats.rules.force_points_bonus = value;
    }
    fn effect_start(&self, s: ObjectId, kind: u16) -> u16 {
        EFFECT_PTRS.iter().position(|p| p.0 == kind).map_or(0, |k| self.c(s).stats.rules.effect_ptrs[k])
    }
    fn set_effect_start(&mut self, s: ObjectId, kind: u16, index: u16) {
        if let Some(k) = EFFECT_PTRS.iter().position(|p| p.0 == kind) {
            self.c_mut(s).stats.rules.effect_ptrs[k] = index;
        }
    }

    /// The rules' races are always there: an entry never sits at address 0.
    fn race_entry_missing(&self, _race: u16) -> Answer<bool> {
        Ok(false)
    }
    fn float_math_exact(&self) -> bool {
        true
    }
}

/// The area of effect's effect type (31).
pub const TYPE_AREA_OF_EFFECT: u16 = 0x1f;

impl EffectLists for RulesView<'_> {
    /// tsl-rules' handler for the type; the dispatcher's 1 where the game's table has none;
    /// Left where the game's own handler would run (not modelled yet).
    fn on_effect_applied(&mut self, o: ObjectId, e: (ObjectId, u32), loading: u32) -> Answer<u32> {
        if let Some(answer) = effect_handlers::on_apply(self, Some(o), Some(e), loading) {
            return answer;
        }
        if self.small_handlers {
            match self.effect_type(e) {
                effect_small::TYPE_BONUS_FEAT => return effect_small::apply_bonus_feat(self, Some(o), Some(e)),
                effect_small::TYPE_ICON => return effect_small::apply_icon(self, Some(o), Some(e)),
                effect_small::TYPE_FORCE_SHIELD => return effect_small::apply_force_shield(self, Some(o), Some(e)),
                effect_small::TYPE_PLAYER_CLASS => return effect_small::apply_108(self, Some(o), Some(e)),
                effect_small::TYPE_PLAYER_CLASS_2 => return effect_small::apply_109(self, Some(o), Some(e)),
                _ => {}
            }
        }
        // Stuns, knockdowns, entangle, haste and slow, deaf, curse, silence and force push
        // (tsl-rules' effect_state, state_view.rs). A round-7 handler this view can't answer
        // (force push without the simulation's walkmesh facts, or a blocked push) is answered
        // as an unmodelled one where the view does so, as before it was standalone.
        if self.state_handlers
            && let Some(answer) = tsl_rules::effect_state::on_apply(self, Some(o), Some(e), loading)
        {
            let round7 = tsl_rules::effect_state::Handler::of(self.effect_type(e), true).is_some_and(|h| !h.round6());
            if answer.is_ok() || !(round7 && self.answer_unmodelled) {
                return answer;
            }
        }
        // The link, the visuals and the beam (tsl-rules), then damage and heal (tsl-combat).
        if self.instant_handlers {
            if let Some(answer) = effect_extra::on_apply(self, Some(o), Some(e), loading) {
                return answer;
            }
            if (self.death_handler || self.effect_type(e) != tsl_combat::effect_type::DEATH)
                && let Some(answer) = tsl_combat::effect_handlers::on_apply(self, Some(o), Some(e), loading)
            {
                return answer;
            }
        }
        let kind = self.effect_type(e);
        if self.area_effects && kind == TYPE_AREA_OF_EFFECT {
            // : the object's AsSWSObject (a creature's is it) else 1; the area of
            // effect itself is the simulation's, from this record. The effect is kept.
            let effect = self.effect_of(e);
            self.writes.aoe_applied.push((o, e.1, effect.data.clone()));
            return Ok(0);
        }
        match effect_handlers::answer_without_handler(kind, true) {
            Some(answer) => Ok(answer),
            None => self.unmodelled(kind, true),
        }
    }
    fn on_effect_removed(&mut self, o: ObjectId, e: (ObjectId, u32)) -> Answer<u32> {
        if let Some(answer) = effect_handlers::on_remove(self, Some(o), Some(e)) {
            return answer;
        }
        if self.small_handlers {
            match self.effect_type(e) {
                effect_small::TYPE_BONUS_FEAT => return effect_small::remove_bonus_feat(self, Some(o), Some(e)),
                effect_small::TYPE_ICON => return effect_small::remove_icon(self, Some(o), Some(e)),
                _ => {}
            }
        }
        if self.state_handlers
            && let Some(answer) = tsl_rules::effect_state::on_remove(self, Some(o), Some(e))
        {
            return answer;
        }
        if self.instant_handlers
            && let Some(answer) = effect_extra::on_remove(self, Some(o), Some(e))
        {
            return answer;
        }
        let kind = self.effect_type(e);
        if self.area_effects && kind == TYPE_AREA_OF_EFFECT {
            // : the area of effect in the effect's object 0 is destroyed (an event).
            let id = self.effect_of(e).objects[0];
            self.writes.aoe_removed.push(id);
            return Ok(1);
        }
        match effect_handlers::answer_without_handler(kind, false) {
            Some(answer) => Ok(answer),
            None => self.unmodelled(kind, false),
        }
    }
    fn world_time(&self) -> Answer<(u32, u32)> {
        Ok(self.server.world_time)
    }
    fn expiry_after(&self, now: (u32, u32), duration: u32) -> Answer<[u32; 2]> {
        self.server.timer.expiry_after(now, duration).need()
    }
    /// The effect, from wherever it is (made to be applied, loose), into the list at `at`.
    fn list_insert(&mut self, o: ObjectId, e: (ObjectId, u32), at: i32) -> Answer<()> {
        let key = e.1;
        let effect = match self.loose.iter().position(|x| x.key == key) {
            Some(i) => self.loose.remove(i),
            None => return Err(Left),
        };
        let list = &mut self.c_mut(o).effects;
        let at = (at.max(0) as usize).min(list.len());
        list.insert(at, effect);
        Ok(())
    }
    /// Out of the list, loose until it's destroyed (an index outside the list: nothing).
    fn list_remove_at(&mut self, o: ObjectId, at: i32) -> Answer<()> {
        let list = &mut self.c_mut(o).effects;
        if at >= 0 && (at as usize) < list.len() {
            let effect = list.remove(at as usize);
            self.loose.push(effect);
        }
        Ok(())
    }
    fn destroy_effect(&mut self, e: (ObjectId, u32)) -> Answer<()> {
        let key = e.1;
        if let Some(i) = self.loose.iter().position(|x| x.key == key) {
            self.loose.remove(i);
        }
        Ok(())
    }
    fn update_effect_ptrs(&mut self, o: ObjectId) -> Answer<()> {
        effect_list::update_effect_ptrs(self, o)
    }
    /// CSWSCreature::UpdateAttributesOnEffect (tsl-rules' attributes.rs).
    fn update_attributes(&mut self, o: ObjectId, e: (ObjectId, u32)) -> Answer<()> {
        attributes::update_attributes_on_effect(self, o, Some(e))
    }
    fn object_by_id(&self, id: u32) -> Answer<Option<ObjectId>> {
        Ok(self.creature(ObjectId(id)).map(|c| c.object.id))
    }
    fn as_sws_object(&self, o: ObjectId) -> Answer<Option<ObjectId>> {
        Ok(Some(o))
    }
    /// CExoArrayList<unsigned long>::AddUnique.
    fn add_effect_target(&mut self, creator: ObjectId, target: u32) -> Answer<()> {
        let list = &mut self.c_mut(creator).effect_fields.effects_on;
        if !list.contains(&target) {
            list.push(target);
        }
        Ok(())
    }
    /// : when the target is a CSWSObject and the creator's list isn't empty, and
    /// none of the target's effects is the creator's, the target leaves the list.
    fn release_effect_target(&mut self, creator: ObjectId, target: u32) -> Answer<()> {
        if self.c(creator).effect_fields.effects_on.is_empty() {
            return Ok(());
        }
        let still = self.creature(ObjectId(target)).is_some_and(|t| t.effects.iter().any(|e| e.creator == creator.0));
        if !still {
            let list = &mut self.c_mut(creator).effect_fields.effects_on;
            if let Some(i) = list.iter().position(|&x| x == target) {
                list.remove(i);
            }
        }
        Ok(())
    }
    fn remove_effect_by_id_nested(&mut self, o: ObjectId, id: u64) -> Answer<u32> {
        effect_list::remove_effect_by_id(self, o, id)
    }
    fn remove_effect_nested(&mut self, o: ObjectId, e: (ObjectId, u32)) -> Answer<()> {
        effect_list::remove_effect(self, o, e)
    }
    /// The death event, for the sim to deliver.
    fn schedule_death(&mut self, c: ObjectId, creator: u32) -> Answer<()> {
        self.writes.deaths.push((c, creator));
        Ok(())
    }
}

impl EffectTicks for RulesView<'_> {
    /// One timer for every object (the game's pause timers aren't modelled).
    fn object_timer(&self, _o: ObjectId) -> Answer<WorldTimer> {
        Ok(self.server.timer)
    }
    fn new_effect_with_id(&mut self) -> Answer<(ObjectId, u32)> {
        let e = game_effect::GameEffect::constructed(1, &mut self.server.effect_counter);
        Ok(self.add_loose(e))
    }
    fn set_effect_type(&mut self, e: (ObjectId, u32), kind: u16) {
        self.effect_mut(e).kind = kind;
    }
    fn set_effect_subtype(&mut self, e: (ObjectId, u32), subtype: u16) {
        self.effect_mut(e).subtype = subtype;
    }
    /// SetCreator: a creature of the view gives its spell being cast (GetEffectSpellId); an
    /// object not here keeps the effect's spell (an area of effect's own creator isn't
    /// modelled).
    fn set_effect_creator(&mut self, e: (ObjectId, u32), id: u32) -> Answer<()> {
        let spell = self.creature(ObjectId(id)).map(|c| c.effect_fields.effect_spell_id);
        let effect = self.effect_mut(e);
        effect.creator = id;
        if let Some(spell) = spell {
            effect.spell = spell;
        }
        Ok(())
    }
    fn apply_effect_nested(&mut self, o: ObjectId, e: (ObjectId, u32), loading: u32, siblings: u32) -> Answer<()> {
        effect_list::apply_effect(self, o, e, loading, siblings)
    }
    /// The view's objects are creatures: never asked.
    fn object_hurt_alive(&self, _o: ObjectId) -> Answer<bool> {
        Err(Left)
    }
    fn tick_poison(&mut self, o: ObjectId, e: (ObjectId, u32), now: (u32, u32)) -> Answer<()> {
        payloads::tick_poison(self, o, e, now)
    }
    fn tick_disease(&mut self, o: ObjectId, e: (ObjectId, u32), now: (u32, u32)) -> Answer<()> {
        payloads::tick_disease(self, o, e, now)
    }
}

impl RulesView<'_> {
    /// poison.2da or disease.2da.
    fn tick_table(&self, poison: bool) -> Option<&crate::c2da::C2da> {
        if poison { self.tables.poison.as_ref() } else { self.tables.disease.as_ref() }
    }
}

impl EffectPayloads for RulesView<'_> {
    fn effect_float(&self, e: (ObjectId, u32), i: usize) -> u32 {
        self.effect_of(e).floats[i & 3]
    }
    fn set_effect_float(&mut self, e: (ObjectId, u32), i: usize, bits: u32) {
        self.effect_mut(e).floats[i & 3] = bits;
    }
    fn set_effect_duration(&mut self, e: (ObjectId, u32), bits: u32) {
        self.effect_mut(e).duration = bits;
    }
    fn set_effect_spell(&mut self, e: (ObjectId, u32), spell: i32) {
        self.effect_mut(e).spell = spell;
    }
    fn set_effect_with_id(&mut self, e: (ObjectId, u32), value: u32) {
        self.effect_mut(e).with_id = value;
    }
    fn set_effect_num_integers(&mut self, e: (ObjectId, u32), n: i32) -> Answer<()> {
        self.effect_mut(e).data.set_num_integers(n);
        Ok(())
    }
    /// CGameEffect(const CGameEffect *), loose until it's applied or queued.
    fn copy_effect(&mut self, e: (ObjectId, u32)) -> Answer<(ObjectId, u32)> {
        let data = game_effect::copy_constructed(&self.effect_of(e).data).need()?;
        Ok(self.add_loose(data))
    }
    fn table_loaded(&self, poison: bool) -> Answer<bool> {
        Ok(self.tick_table(poison).is_some())
    }
    fn table_int(&self, poison: bool, row: i32, column: &[u8]) -> Answer<(Option<i32>, bool)> {
        Ok(self.tick_table(poison).need()?.int_entry(row, column))
    }
    fn table_string(&self, poison: bool, row: i32, column: &[u8]) -> Answer<Option<Vec<u8>>> {
        let (text, found) = self.tick_table(poison).need()?.string_entry(row, column);
        Ok(found.then_some(text))
    }
    fn gui_busy(&self) -> Answer<bool> {
        Ok(self.server.conversation_active)
    }
    /// The event recorded with the effect as it stands; a loose effect (one a tick made) is
    /// the event's now, one in a list stays there until the event removes it.
    fn queue_effect_event(&mut self, creator: u32, target: u32, kind: u32, e: (ObjectId, u32)) -> Answer<()> {
        let effect = self.effect_of(e).data.clone();
        // A removal names an effect that stays where it is (a handler queues its own effect's
        // end and is kept all the same: poison, disease); an application hands it over.
        if kind != tsl_rules::payloads::EVENT_REMOVE_EFFECT
            && let Some(i) = self.loose.iter().position(|x| x.key == e.1)
        {
            self.loose.remove(i);
        }
        self.writes.events.push(EffectEvent { creator, target: ObjectId(target), kind, key: e.1, effect });
        Ok(())
    }
    fn remove_effect_by_type_nested(&mut self, o: ObjectId, spell: i32, kind: u32, first: i32) -> Answer<()> {
        effect_list::remove_effect_by_type(self, o, spell, kind, first)
    }
    /// CSWSCreature::SavingThrowRoll(save, dc, kind, versus, 1, 0, 0) (tsl-combat's `saves`, the
    /// message broadcast to the clients rather than kept in an attack): made (1) or immune (2) is
    /// a pass, whatever else a fail.
    fn saving_throw(&mut self, c: ObjectId, save: u8, dc: u16, kind: u8, versus: u32) -> Answer<bool> {
        Ok(tsl_combat::saves::saving_throw_roll(self, c, save, dc, kind, versus, 0)? != 0)
    }
    fn run_script(&mut self, name: &[u8], o: ObjectId) -> Answer<()> {
        self.writes.scripts.push((name.to_vec(), o));
        Ok(())
    }
    fn floaty_to_self(&mut self, c: ObjectId, data: u32) -> Answer<()> {
        self.writes.floaties.push((c, data));
        Ok(())
    }
    /// A day on (the game stores two locals it never set: see the trait).
    fn disease_next_tick(&self, _o: ObjectId, now: (u32, u32)) -> Answer<(u32, u32)> {
        Ok((now.0.wrapping_add(1), now.1))
    }
}

impl Links for RulesView<'_> {
    /// The link, out of its parent and loose (the parent's pointer cleared, as SetLinked(0, 0)
    /// does after).
    fn take_link(&mut self, e: (ObjectId, u32), i: usize) -> Option<(ObjectId, u32)> {
        let link = self.effect_mut(e).data.links[i & 1].take()?;
        Some(self.add_loose(*link))
    }
    fn update_linked(&mut self, e: (ObjectId, u32)) -> Answer<()> {
        let spells: Vec<(u32, i32)> = self.creatures.iter().map(|c| (c.object.id.0, c.effect_fields.effect_spell_id)).collect();
        let creator_and_spell = |id: u32, spell: i32| -> Answer<(u32, i32)> { Ok((id, spells.iter().find(|s| s.0 == id).map_or(spell, |s| s.1))) };
        game_effect::update_links(&mut self.effect_mut(e).data, &creator_and_spell)
    }
    fn clear_links(&mut self, e: (ObjectId, u32)) {
        self.effect_mut(e).data.links = [None, None];
    }
    fn set_effect_object(&mut self, e: (ObjectId, u32), i: usize, id: u32) {
        self.effect_mut(e).objects[i & 3] = id;
    }
}

impl AreaEffects for RulesView<'_> {
    type Area = ObjectId;
    fn area_id(&self, a: ObjectId) -> u32 {
        a.0
    }
    /// CSWSArea::ApplyEffect for EffectAreaOfEffect: recorded for the simulation to spawn.
    fn create_area_of_effect(&mut self, a: ObjectId, e: (ObjectId, u32), position: [u32; 3], orientation: u32) -> Answer<()> {
        let effect = self.effect_of(e).data.clone();
        self.writes.aoe_at_location.push((a, position, orientation, effect));
        Ok(())
    }
    fn play_visual_effect(&mut self, a: ObjectId, visual: i32, position: [u32; 3]) -> Answer<()> {
        self.writes.visuals.push((a, visual, position));
        Ok(())
    }
    fn area_apply_effect_nested(&mut self, a: ObjectId, e: (ObjectId, u32), position: [u32; 3], orientation: u32) -> Answer<()> {
        payloads::area_apply_effect(self, a, e, position, orientation)
    }
}

impl effect_small::SmallWorld for RulesView<'_> {
    fn bonus_feat_list(&self, s: ObjectId) -> Answer<effect_small::U16List> {
        let r = &self.c(s).stats.rules;
        Ok(effect_small::U16List { items: r.bonus_feats.clone(), capacity: r.bonus_feat_capacity })
    }
    fn set_bonus_feat_list(&mut self, s: ObjectId, _before: &effect_small::U16List, after: &effect_small::U16List) -> Answer<()> {
        let r = &mut self.c_mut(s).stats.rules;
        r.bonus_feats = after.items.clone();
        r.bonus_feat_capacity = after.capacity;
        Ok(())
    }
    fn icon_list(&self, c: ObjectId) -> Answer<Vec<effect_small::IconEntry>> {
        Ok(self.c(c).effect_fields.icons.clone())
    }
    /// effecticon.2da.
    fn icon_table_text(&self, row: i32, column: &[u8]) -> Answer<(Vec<u8>, bool)> {
        Ok(self.tables.combat.effect_icons.as_ref().need()?.string_entry(row, column))
    }
    fn icon_table_int(&self, row: i32, column: &[u8]) -> Answer<(Option<i32>, bool)> {
        Ok(self.tables.combat.effect_icons.as_ref().need()?.int_entry(row, column))
    }
    fn icon_insert(&mut self, c: ObjectId, entry: &effect_small::IconEntry, at: usize) -> Answer<()> {
        let list = &mut self.c_mut(c).effect_fields.icons;
        list.insert(at.min(list.len()), entry.clone());
        Ok(())
    }
    fn icon_remove(&mut self, c: ObjectId, at: usize) -> Answer<()> {
        let list = &mut self.c_mut(c).effect_fields.icons;
        if at < list.len() {
            list.remove(at);
        }
        Ok(())
    }
    /// GetClientObjectByObjectId(id) is the player whose creature has the id (CServerExoAppInternal
    /// ), and its is the id: the player's creature (`RulesServer::player`).
    fn is_client_creature(&self, c: ObjectId) -> Answer<bool> {
        Ok(c.0 != INVALID.0 && self.server.player == c.0)
    }
    fn any_race_byte(&self) -> Answer<u8> {
        Ok(self.tables.races.len() as u8)
    }
    /// : the appearance block's appearance.
    fn creature_appearance(&self, c: ObjectId) -> u16 {
        self.c(c).appearance.appearance_type
    }
    fn client_force_shield(&self, c: ObjectId) -> Answer<bool> {
        Ok(self.c(c).effects.iter().any(|e| e.kind == effect_small::TYPE_FORCE_SHIELD))
    }
    /// forceshields.2da, GetINTEntry by row label: a label
    /// the table lacks writes nothing and isn't found.
    fn shield_table_int(&self, row: &[u8], column: &[u8]) -> Answer<(Option<i32>, bool)> {
        let table = self.tables.combat.force_shields.as_ref().need()?;
        Ok(match table.row_by_label(row) {
            Some(r) => table.int_entry(r, column),
            None => (None, false),
        })
    }
}

/// reads: the view's creatures (an id it doesn't hold is left; OBJECT_INVALID finds
/// no object), and rand on the view's seed.
impl effect_extra::MissScatter for RulesView<'_> {
    fn scatter_position(&mut self, id: u32) -> Answer<Option<[f32; 3]>> {
        if id == INVALID.0 {
            return Ok(None);
        }
        Ok(Some(self.creature(ObjectId(id)).ok_or(Left)?.object.position.map(f32::from_bits)))
    }
    fn scatter_is_creature(&mut self, id: u32) -> Answer<bool> {
        Ok(self.creature(ObjectId(id)).is_some())
    }
    fn scatter_rand(&mut self) -> i32 {
        let (next, value) = tsl_rules::dice::rand_step(self.server.rand_seed);
        self.server.rand_seed = next;
        value
    }
}

impl effect_extra::VisualWorld for RulesView<'_> {
    fn effect_object(&self, e: (ObjectId, u32), i: usize) -> u32 {
        self.effect_of(e).objects[i & 3]
    }
    /// The view's objects are creatures (type 5).
    fn object_type_byte(&self, _o: ObjectId) -> u8 {
        5
    }
    fn object_in_area(&self, o: ObjectId) -> Answer<bool> {
        Ok(self.c(o).object.area != INVALID)
    }
    /// visualeffects.2da's Type_FD for the row labelled with the number.
    fn visual_type(&self, visual: i32) -> Answer<Option<Vec<u8>>> {
        let table = self.tables.combat.visual_effects.as_ref().need()?;
        let Some(row) = table.row_by_label(visual.to_string().as_bytes()) else { return Ok(None) };
        let (text, found) = table.string_entry(row, b"Type_FD");
        Ok(found.then_some(text))
    }
    /// standalone (tsl-rules `effect_extra::miss_scatter`): the game's (0, 0, 0) after its
    /// rand draws on the view's seed; left when either object isn't one of the view's creatures.
    fn miss_point(&mut self, creator: u32, o: ObjectId) -> Answer<([f32; 3], u8)> {
        let point = effect_extra::miss_scatter(self, creator, o.0)?;
        let z = f32::from_bits(self.c(o).object.position[2]);
        Ok((point, effect_extra::miss_kind(point[2], z)))
    }
    /// Recorded when the player's creature is within 252 m of the object.
    fn send_client_visual(&mut self, o: ObjectId, visual: &effect_extra::ClientVisual) -> Answer<()> {
        let Some(player) = self.creature(ObjectId(self.server.player)) else { return Ok(()) };
        let (p, q) = (player.object.position.map(f32::from_bits), self.c(o).object.position.map(f32::from_bits));
        let d: [f64; 3] = std::array::from_fn(|i| (p[i] - q[i]) as f64);
        if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= 252.0 * 252.0 {
            self.writes.client_visuals.push((o, visual.clone()));
        }
        Ok(())
    }
    fn add_looping_visual(&mut self, o: ObjectId, visual: u16, target: u32, flag: u8) -> Answer<()> {
        if let Some(c) = self.owned(o) {
            c.effect_fields.looping_visuals.push((visual, target, flag));
        }
        Ok(())
    }
    fn remove_looping_visual(&mut self, o: ObjectId, visual: u16) -> Answer<()> {
        if let Some(c) = self.owned(o)
            && let Some(i) = c.effect_fields.looping_visuals.iter().rposition(|v| v.0 == visual)
        {
            c.effect_fields.looping_visuals.remove(i);
        }
        Ok(())
    }
    fn play_animation(&mut self, o: ObjectId, animation: u16) -> Answer<()> {
        self.combat.animations.push((o, animation));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn difficulty_level_uses_server_info_column_separately_from_client_option() {
        let mut server = RulesServer::default();
        assert_eq!(server.difficulty, 1, "CClientOptions normal difficulty defaults to 1");
        assert_eq!(server.server_difficulty_level, 2, "CServerInfo::SetDifficultyLevel(2) normal column");
        server.difficulty = 0; // Easy client option must not shift difficulty.2da column off 2.
        let tables = RuleTables::load(|_| None);
        let view = RulesView::new(&tables, Vec::new(), server);
        assert_eq!(view.difficulty_level(), Ok(2));
    }

    #[test]
    fn missing_creature_returns_safe_defaults_instead_of_panicking() {
        let tables = RuleTables::load(|_| None);
        let mut view = RulesView::new(&tables, Vec::new(), RulesServer::default());
        let missing = ObjectId(0x9999);
        assert!(!view.object_is_creature(missing));
        assert!(view.object_effects(missing).is_err());
        assert_eq!(view.only_visuals(missing), 0);
        view.set_only_visuals(missing, 1);
        assert_eq!(view.damage_immunity_raw(missing, 0), 0);
        view.set_damage_immunity_raw(missing, 0, 10);
    }

    #[test]
    fn wired_rules_view_and_combat_view_queries() {
        use tsl_combat::Fields;
        use tsl_rules::effect_extra::VisualWorld;
        use tsl_rules::effect_small::SmallWorld;

        let tables = RuleTables::load(|_| None);
        let mut c = Creature::new(ObjectId(10));
        c.stats.is_pc = 0;
        c.party_member = 0;
        c.object.area = INVALID;
        c.perception.push(crate::creature::Perceived { id: 20, flags: 1 });
        c.perception.push(crate::creature::Perceived { id: 21, flags: 2 }); // heard only, not seen
        c.set_field(0x0548, 4, 20);
        c.set_field(0x0550, 4, 21);
        c.stats.rules.fury_rank = 8; // Improved Fury -> stance 2 (+3 damage)
        c.stats.rules.ability_modifiers[3] = 4; // INT mod = +4
        c.effect_fields.effect_spell_id = 42;
        c.effect_fields.effects_on.push(999);
        let mut shield = GameEffect::new(1, 1);
        shield.kind = effect_small::TYPE_FORCE_SHIELD;
        c.effects.push(Effect::of(shield));

        let mut view = RulesView::new_mut(&tables, vec![&mut c], RulesServer::default());
        // Perception visibility wired.
        let seen_e = view.visible_entry(ObjectId(10), 20).unwrap().unwrap();
        assert!(view.visible_seen(seen_e));
        let heard_e = view.visible_entry(ObjectId(10), 21).unwrap().unwrap();
        assert!(!view.visible_seen(heard_e));
        assert_eq!(view.visible_entry(ObjectId(10), 99), Ok(None));
        // Targets, stance, dying, shield, object_in_area, casting_spell, stats_byte(0xf4).
        assert_eq!(view.attack_target(ObjectId(10)), 20);
        assert_eq!(view.attempted_attack_target(ObjectId(10)), 21);
        assert_eq!(view.stance(ObjectId(10)), 2);
        assert_eq!(view.dying(ObjectId(10)), 0);
        assert_eq!(view.client_force_shield(ObjectId(10)), Ok(true));
        assert_eq!(view.object_in_area(ObjectId(10)), Ok(false));
        assert_eq!(view.casting_spell(ObjectId(10)), 42);
        assert_eq!(view.stats_byte(ObjectId(10), 0xf4), 4);
        // release_effect_target cleans despawned targets instead of leaking them.
        view.release_effect_target(ObjectId(10), 999).unwrap();
        assert!(view.c(ObjectId(10)).effect_fields.effects_on.is_empty());
        // Placing in area 0 (a valid ObjectId(0) area) reports object_in_area == true.
        view.c_mut(ObjectId(10)).object.area = ObjectId(0);
        assert_eq!(view.object_in_area(ObjectId(10)), Ok(true));
    }

    #[test]
    fn undivided_balance_proximity_scaling_gate_window_and_cap_enforced_in_rules_view() {
        let tables = RuleTables::load(|_| None);
        let exile_id = ObjectId(0x8000_0001);
        let droid_id = ObjectId(0x8000_0002);

        let mut exile = Creature::new(exile_id);
        exile.stats.race = 6;
        exile.stats.abilities = [10, 10, 10, 10, 10, 12]; // CHA base = 12 (+1 mod)
        exile.stats.rules.ability_modifiers = [0, 0, 0, 0, 0, 1];
        exile.stats.good_evil = 50;

        let mut droid = Creature::new(droid_id);
        droid.stats.race = 5;
        droid.stats.abilities = [10, 10, 10, 10, 10, 12];
        droid.stats.rules.ability_modifiers = [0, 0, 0, 0, 0, 1];
        droid.stats.good_evil = 50;

        // 1. Below 50 cumulative alignment shifts -> strictly 0 CHA even at exact center 50!
        assert_eq!(proximity_balance_cha_bonus(50, 0), 0);
        assert_eq!(proximity_balance_cha_bonus(50, 49), 0);
        let mut srv = RulesServer::default();
        srv.set_exile_undivided_balance(exile_id.0, 50, 49);
        assert_eq!(srv.balance_cha_bonus, None);

        // 2. Earned (>= 50): exact proximity ramp +1 (40..42, 58..60) -> +2 (43..45, 55..57) -> +3 (46..54).
        for (ge, want_bonus, want_score, want_mod) in [
            (39u16, 0i32, 12u8, 1i8),
            (40, 1, 13, 1),
            (42, 1, 13, 1),
            (43, 2, 14, 2),
            (45, 2, 14, 2),
            (46, 3, 15, 2),
            (50, 3, 15, 2),
            (54, 3, 15, 2),
            (55, 2, 14, 2),
            (57, 2, 14, 2),
            (58, 1, 13, 1),
            (60, 1, 13, 1),
            (61, 0, 12, 1),
        ] {
            exile.stats.good_evil = ge;
            let mut s = RulesServer::default();
            s.set_exile_undivided_balance(exile_id.0, ge, 50);
            let view = RulesView::new(&tables, vec![&exile], s);
            assert_eq!(view.balance_charisma_bonus(exile_id), want_bonus, "ge={ge}");
            assert_eq!(tsl_rules::stats::ability_score(&view, exile_id, Ability::Cha), Ok(want_score), "ge={ge}");
            assert_eq!(view.ability_modifier(exile_id, Ability::Cha), want_mod, "ge={ge}");
        }

        // 3. Defense-in-depth in RulesView: stale/oversized server bonus is clamped to +3, dropped
        //    outside 40..=60, and NEVER granted to droids (race == 5)!
        exile.stats.good_evil = 50;
        let view_cap = RulesView::new(
            &tables,
            vec![&exile],
            RulesServer { balance_cha_bonus: Some((exile_id.0, 9)), ..Default::default() },
        );
        assert_eq!(view_cap.balance_charisma_bonus(exile_id), 3);
        drop(view_cap);

        exile.stats.good_evil = 38;
        let view_stale = RulesView::new(
            &tables,
            vec![&exile],
            RulesServer { balance_cha_bonus: Some((exile_id.0, 3)), ..Default::default() },
        );
        assert_eq!(view_stale.balance_charisma_bonus(exile_id), 0);
        drop(view_stale);

        let view_droid = RulesView::new(
            &tables,
            vec![&droid],
            RulesServer { balance_cha_bonus: Some((droid_id.0, 3)), ..Default::default() },
        );
        assert_eq!(view_droid.balance_charisma_bonus(droid_id), 0);
    }
}
