//! The calls they make into code other packages lift (the client creature, SetActivity, the stealth
//! effects, the excitement timer, the action queue, the equip actions, the GUI's timing event) go
//! through [`StateCalls`], Left until an implementation answers them. GetSpotCheckDistance
//! and GetListenCheckDistance are [`spot_check_distance`] and
//! [`listen_check_distance`] (srv-cre-heartbeat registered both).

use crate::creature_field as cf;
use crate::*;

/// CSWSCreature fields these functions read and write besides [`crate::creature_field`]'s.
pub mod field {
    use crate::CreatureField;
    pub const FLAG_8: CreatureField = CreatureField(0x130, 1);
    /// : the last hostile actor (CSWSObject's; SetLastHostileActor(id, 1) stores it).
    pub const LAST_HOSTILE: CreatureField = CreatureField(0x17c, 4);
    /// : plot.
    pub const PLOT: CreatureField = CreatureField(0xfc, 4);
    /// : commandable.
    pub const COMMANDABLE: CreatureField = CreatureField(0xec, 4);
    pub const ALWAYS_UPDATE: CreatureField = CreatureField(0x260, 4);
    pub const DETECT_MODE: CreatureField = CreatureField(0x510, 1);
    pub const STEALTH_MODE: CreatureField = CreatureField(0x511, 1);
    pub const STEALTH_ARGUMENT: CreatureField = CreatureField(0x11e4, 4);
    /// (a byte): the combat mode; the one asked for while a round runs.
    pub const COMBAT_MODE: CreatureField = CreatureField(0x512, 1);
    pub const NEXT_COMBAT_MODE: CreatureField = CreatureField(0x513, 1);
    /// : the combat state's countdown (8000 ms on entering; AIUpdate leaves combat at 0)
    /// : it is held; (a byte): the kind the state was entered with (1 attacked).
    pub const COMBAT_TIMER: CreatureField = CreatureField(0x524, 4);
    pub const COMBAT_HOLD: CreatureField = CreatureField(0x528, 4);
    pub const COMBAT_KIND: CreatureField = CreatureField(0x11e8, 1);
    /// (a float's bits): the spot range (ranges.2da's PrimaryRange of its row).
    pub const SPOT_RANGE: CreatureField = CreatureField(0x101c, 4);
    /// (a float's bits): the listen range (SecondaryRange).
    pub const LISTEN_RANGE: CreatureField = CreatureField(0x1020, 4);
    /// : the stats' IsPC as the creature copied it (the GUI's timing bar is a player's).
    pub const PC: CreatureField = CreatureField(0x10e8, 4);
    /// : a party member.
    pub const PARTY: CreatureField = CreatureField(0x11ac, 4);
    pub const ATTACKERS_CURSOR: CreatureField = CreatureField(0x11a8, 4);
}

/// The value SetCombatState's countdown starts from (0x1f40 ms).
pub const COMBAT_COUNTDOWN: u32 = 8000;
/// The neutral faction (its creatures never fight: SetCombatState forces 0).
pub const NEUTRAL_FACTION: u32 = 5;
/// SetCombatMode's feedback when the hands' weapon doesn't suit the mode (0xbc).
pub const FEEDBACK_MODE_UNSUITED: u16 = 0xbc;
/// The combat modes' activities (SetActivity bits), by mode 1-6.
pub const MODE_ACTIVITIES: [(u8, u32); 6] = [(1, 0x400), (2, 0x100), (3, 0x200), (4, 0x800), (5, 0x1000), (6, 0x2000)];
/// ranges.2da's rows and GetSpotCheckDistance read PrimaryRange from.
pub const RANGE_ROW_ALLY: i32 = 0xb;
pub const RANGE_ROW_COMBAT_SPOT: i32 = 0x12;
pub const PARTY_ALLY_RANGE: f32 = 30.0;
pub const HOSTILE_BELOW: i32 = 11;

/// A node of a creature's action queue as ClearHostileActionsVersus reads it:
/// its type (+0), group and parameter words.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct QueueNode {
    pub kind: u32,
    pub group: u16,
    pub words: Vec<u32>,
}

impl QueueNode {
    fn word(&self, i: usize) -> u32 {
        self.words.get(i).copied().unwrap_or(0)
    }
}

/// A creature's action queue, for ClearHostileActionsVersus.
pub trait ActionGroups {
    /// The nodes, head first.
    fn nodes(&self) -> Answer<Vec<QueueNode>>;
    /// : every node of the group taken off and destroyed (no ClearAction).
    fn remove_group(&mut self, group: u16) -> Answer<()>;
    /// : an action type a script can see (tsl-nwscript's ACTION_* table).
    fn script_visible(&self, kind: u32) -> bool;
}

/// What the state functions ask of code outside this crate. Each is Left until an implementation
/// answers it.
pub trait StateCalls: Handles {
    /// CSWSCreature::GetClientCreature, and when there is one CSWCCreature::SetCombatState
    /// (state) on it. Ok with nothing to do for a creature without a client creature.
    fn client_combat_state(&mut self, _c: Self::Creature, _state: u32) -> Answer<()> {
        Err(Left)
    }
    /// CancelCombat's CSWCCreature::SetCombatMode(0) on the client creature, when there is one.
    fn client_combat_mode_off(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::SetActivity(kind, on, 0).
    fn set_activity_flag(&mut self, _c: Self::Creature, _kind: u32, _on: u32) -> Answer<()> {
        Err(Left)
    }
    /// : the stealth and detect modes' effects brought up to date (the mode setters
    /// end with it).
    fn update_mode_effects(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// CSWSFaction::GetMemberList of the creature's faction: the ids, in
    /// the list's order.
    fn faction_members(&self, _c: Self::Creature) -> Answer<Vec<u32>> {
        Err(Left)
    }
    /// on a creature: its excitement ( from a 2DA's DURATION; the area's
    /// battle music when a player is near).
    fn excite(&mut self, _c: Self::Creature, _kind: u8) -> Answer<()> {
        Err(Left)
    }
    fn area_objects(&self, _c: Self::Creature) -> Answer<Vec<u32>> {
        Err(Left)
    }
    /// ClearHostileActionsVersus(versus) on a creature: [`clear_hostile_actions_versus`] over its
    /// queue, the implementation's to run (the queue is the action code's).
    fn clear_hostile_actions(&mut self, _c: Self::Creature, _versus: Option<u32>) -> Answer<()> {
        Err(Left)
    }
    /// CServerExoApp::GetClientObjectByObjectId(own id) and GetSWSMessage, and with both
    /// CSWSMessage::SendServerToPlayerGuiTimingEvent(client, on, kind, ms).
    fn gui_timing_event(&mut self, _c: Self::Creature, _on: u32, _kind: u8, _ms: u32) -> Answer<()> {
        Err(Left)
    }
    /// The round's action list, head first (each action's words in `raw`).
    fn round_actions(&self, _r: Self::Round) -> Answer<Vec<RoundActionData>> {
        Err(Left)
    }
    /// CExoLinkedList::Remove of the round's action at `index`, then its destructor and operator
    /// delete.
    fn remove_round_action(&mut self, _r: Self::Round, _index: usize) -> Answer<()> {
        Err(Left)
    }
    /// CServerExoApp::GetItemByGameObjectID(id) finds an item.
    fn item_exists(&self, _id: u32) -> Answer<bool> {
        Err(Left)
    }
    /// CSWSCreature::AddEquipItemActions(item, slot, 1, 1, run, x, 0, 0).
    fn add_equip_actions(&mut self, _c: Self::Creature, _item: u32, _slot: u32, _run: u32, _x: u32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::AddUnequipActions(item, to, 1, 1, run, 0, 0).
    fn add_unequip_actions(&mut self, _c: Self::Creature, _item: u32, _to: u32, _run: u32) -> Answer<()> {
        Err(Left)
    }
    /// The creature's list of attackers.
    fn attackers(&self, _c: Self::Creature) -> Answer<Option<Vec<u32>>> {
        Err(Left)
    }
    /// The list replaced.
    fn set_attackers(&mut self, _c: Self::Creature, _list: Option<Vec<u32>>) -> Answer<()> {
        Err(Left)
    }
    /// calls: CSWSObject::AddAction(0x34, 0xffff, no parameters), then
    fn queue_wait_action(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
}

// --- SetCombatState --------------------------------------------------------------------------

pub fn set_last_attack_target<W: Fields + ?Sized>(w: &mut W, c: W::Creature, id: u32) {
    w.set_creature_field(c, cf::LAST_ATTACK_TARGET, id);
}

pub fn set_not_party<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature) {
    let party = w.party_member(c);
    w.set_creature_field(c, cf::NOT_PARTY, (party == 0) as u32);
}

pub fn set_flag_byte(flags: &mut [u8; 0x20], index: i32, value: u8) {
    if (0..0x20).contains(&index) {
        flags[index as usize] = value;
    }
}

/// - a creature of the neutral faction is never in combat: state 0
/// - a party member leaving combat: on
/// - entering (state 1 from another) with kind 1, not a party member and 0: rand % 10
/// below 3 broadcasts a battle cry
/// - in combat: = 8000, and = kind unless it is 1 already
/// - with kind 1 the client creature's SetCombatState(state), when there is one.
pub fn set_combat_state<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature, state: u32, kind: u8, hold: u32) -> Answer<()> {
    let s = w.creature_stats(c).need()?;
    let mut state = state;
    if w.stats_faction(s)? == NEUTRAL_FACTION {
        state = 0;
    }
    let party = w.party_member(c);
    if party != 0 && state == 0 {
        w.set_creature_field(c, field::FLAG_8, 0);
    }
    if w.creature_field(c, cf::IN_COMBAT) != state && state == 1 && kind == 1 && w.party_member(c) == 0 && w.creature_field(c, cf::DYING) == 0 && rand(w)? % 10 < 3 {
        w.broadcast_battle_cry(c)?;
    }
    w.set_creature_field(c, cf::IN_COMBAT, state);
    w.set_creature_field(c, field::COMBAT_HOLD, hold);
    if state != 0 {
        w.set_creature_field(c, field::COMBAT_TIMER, COMBAT_COUNTDOWN);
        if w.creature_field(c, field::COMBAT_KIND) != 1 {
            w.set_creature_field(c, field::COMBAT_KIND, kind as u32);
        }
    } else {
        w.set_creature_field(c, field::COMBAT_TIMER, 0);
        w.set_creature_field(c, field::COMBAT_KIND, 0);
        w.set_creature_field(c, field::COMBAT_HOLD, 0);
        w.set_creature_field(c, cf::NOT_PARTY, 1);
        w.set_creature_field(c, cf::ROUND_KIND, u32::MAX);
        w.set_creature_field(c, cf::LAST_ROUND_KIND, u32::MAX);
        w.set_creature_field(c, cf::LAST_ROUND_TARGET, INVALID_OBJECT);
        w.set_creature_field(c, field::LAST_HOSTILE, INVALID_OBJECT);
        w.set_creature_field(c, cf::SPELL_ROUND_FIELD, u32::MAX);
        w.set_creature_field(c, cf::LAST_SPELL_ROUND_FIELD, u32::MAX);
        w.set_creature_field(c, cf::LAST_SPECIAL, 0);
        w.set_creature_field(c, cf::LAST_ROUND_SPECIAL, 0);
        let r = w.combat_round(c).need()?;
        w.clear_all_attacks(r)?;
        w.round_actions_clear(r)?;
        set_last_attack_target(w, c, INVALID_OBJECT);
        w.set_creature_field(c, cf::ATTACK_TARGET, INVALID_OBJECT);
        w.set_creature_field(c, cf::SECOND_TARGET, INVALID_OBJECT);
        w.set_creature_field(c, cf::FIELD_56C, INVALID_OBJECT);
        w.round_set(r, RoundValue::EngagedTarget, INVALID_OBJECT);
        if w.round_get(r, RoundValue::Active) != 0 {
            w.end_combat_round(c, 0)?;
        }
    }
    if kind == 1 {
        w.client_combat_state(c, state)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn combat_end_warning(id: u32, tag: &str, timer: i32, length: i32, master_flag: i32, slave_flag: i32, master: u32, master_tag: Option<&str>) -> String {
    let master_tag = match master_tag {
        None => "",
        Some("") => "NULL",
        Some(t) => t,
    };
    format!("WARNING:  {id:x} {tag} {timer} {length} {master_flag} {slave_flag} {master:x} {master_tag} 0")
}

/// CSWSCreature::GetSpotCheckDistance: the spot range
/// or for a creature in combat that isn't the server's player creature
/// ranges.2da row 0x12's PrimaryRange (GetFLOATEntry always stores: a missing cell gives the
/// table's default).
pub fn spot_check_distance<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<f32> {
    let mut range = f32::from_bits(w.creature_field(c, field::SPOT_RANGE));
    if w.creature_field(c, cf::IN_COMBAT) != 0 {
        let player = w.server_player_creature_id()?;
        if w.creature_by_object_id(player)? != Some(c) {
            // GetFLOATEntry stores into the range found or not (the default's atof).
            range = w.float_entry(Table::Ranges, RANGE_ROW_COMBAT_SPOT, c"PrimaryRange")?.0;
        }
    }
    Ok(range)
}

/// CSWSCreature::GetListenCheckDistance: as [`spot_check_distance`] with the listen
/// range and ranges.2da row 0x12's SecondaryRange.
pub fn listen_check_distance<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<f32> {
    let mut range = f32::from_bits(w.creature_field(c, field::LISTEN_RANGE));
    if w.creature_field(c, cf::IN_COMBAT) != 0 {
        let player = w.server_player_creature_id()?;
        if w.creature_by_object_id(player)? != Some(c) {
            range = w.float_entry(Table::Ranges, RANGE_ROW_COMBAT_SPOT, c"SecondaryRange")?.0;
        }
    }
    Ok(range)
}

/// The kind SetCombatState is called with against `other`: 1 when `other`'s last attack target
/// or second target is this creature, else 2.
fn kind_against(id: u32, last: u32, second: u32) -> u8 {
    if last == id || second == id { 1 } else { 2 }
}

pub fn combat_state_versus<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature, other: u32) -> Answer<()> {
    let (mut last, mut second) = (INVALID_OBJECT, INVALID_OBJECT);
    if let Some(o) = w.creature_by_object_id(other)? {
        last = w.creature_field(o, cf::LAST_ATTACK_TARGET);
        second = w.creature_field(o, cf::SECOND_TARGET);
    }
    let own = w.creature_id(c);
    if w.reputation(c, other)? < HOSTILE_BELOW || other == own {
        set_combat_state(w, c, 1, kind_against(own, last, second), 0)?;
    }
    if w.creature_field(c, field::PLOT) != 0 {
        return Ok(());
    }
    let members = w.faction_members(c)?;
    for member in members {
        let Some(o) = w.object_by_id(member)? else { continue };
        let theirs = w.object_position(o);
        let mine = w.position(c);
        let d = roll::difference(mine, theirs);
        let creature = w.object_creature(o)?;
        let reach = if w.party_member(c) != 0 {
            PARTY_ALLY_RANGE
        } else if let Some(m) = creature {
            spot_check_distance(w, m)?
        } else {
            let (v, found) = w.float_entry(Table::Ranges, RANGE_ROW_ALLY, c"PrimaryRange")?;
            if found { v } else { 0.0 }
        };
        let d2 = ((d[0] as f64 * d[0] as f64 + d[1] as f64 * d[1] as f64) + d[2] as f64 * d[2] as f64) as f32;
        let reach2 = (reach as f64 * reach as f64) as f32;
        // `fcompp` with the reach squared on top: below (or unordered) is out of reach.
        let near = !(reach2 < d2 || reach2.is_nan() || d2.is_nan());
        if !near && w.creature_field(c, field::ALWAYS_UPDATE) == 0 {
            continue;
        }
        // The member's GetReputation: through null for a member that isn't a creature (Left).
        let m = creature.need()?;
        if w.reputation(m, other)? < HOSTILE_BELOW {
            let id = w.creature_id(m);
            set_combat_state(w, m, 1, kind_against(id, last, second), 0)?;
            w.excite(m, 1)?;
        }
    }
    Ok(())
}

pub fn queue_combat_wait<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature) -> Answer<bool> {
    let commandable = w.creature_field(c, field::COMMANDABLE) != 0;
    if commandable {
        w.queue_wait_action(c)?;
    }
    Ok(commandable)
}

// --- the combat, detect and stealth modes -----------------------------------------------------

/// The right hand's weapon is ranged; None for an empty hand.
fn right_hand_ranged<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<Option<bool>> {
    let inventory = w.inventory(c).need()?;
    let Some(item) = w.item_in_slot(inventory, tsl_rules::stats::SLOT_RIGHT)? else { return Ok(None) };
    let base = w.item_base(item)?.need()?;
    Ok(Some(w.base_field(base, tsl_rules::BaseItemField::Ranged) as u8 > 0))
}

/// Modes 5 and 6 need the hands' weapon to suit them: 5 an empty right hand, 6 a ranged weapon in
/// it. False: SendFeedbackMessage(0xbc, 0) and nothing more.
fn mode_suits<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, mode: u8) -> Answer<bool> {
    let suits = match mode {
        5 => right_hand_ranged(w, c)?.is_none(),
        6 => right_hand_ranged(w, c)? == Some(true),
        _ => true,
    };
    if !suits {
        w.send_feedback(c, FEEDBACK_MODE_UNSUITED, None);
    }
    Ok(suits)
}

pub fn set_combat_mode<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature, mode: u8, by_hand: u32) -> Answer<()> {
    let current = w.creature_field(c, field::COMBAT_MODE) as u8;
    let mut old = 0u8;
    let mut changed = false;
    if by_hand == 1 {
        old = current;
        if !mode_suits(w, c, mode)? {
            return Ok(());
        }
        if matches!(mode, 1..=3) && right_hand_ranged(w, c)? == Some(true) {
            w.send_feedback(c, FEEDBACK_MODE_UNSUITED, None);
            return Ok(());
        }
        w.set_creature_field(c, field::COMBAT_MODE, mode as u32);
        changed = true;
    } else if mode == 4 && current != 4 {
        old = current;
        w.set_creature_field(c, field::COMBAT_MODE, 4);
        changed = true;
    } else if mode != current {
        let r = w.combat_round(c).need()?;
        if w.round_get(r, RoundValue::Active) == 1 {
            w.set_creature_field(c, field::NEXT_COMBAT_MODE, mode as u32);
        } else {
            if !mode_suits(w, c, mode)? {
                return Ok(());
            }
            old = w.creature_field(c, field::COMBAT_MODE) as u8;
            w.set_creature_field(c, field::COMBAT_MODE, mode as u32);
            changed = true;
        }
    }
    if changed && let Some(&(m, bit)) = MODE_ACTIVITIES.iter().find(|&&(m, _)| mode == m || old == m) {
        w.set_activity_flag(c, bit, (mode == m) as u32)?;
    }
    Ok(())
}

pub fn set_detect_mode<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature, mode: u8) -> Answer<()> {
    if w.creature_field(c, field::DETECT_MODE) as u8 != mode {
        w.set_creature_field(c, field::DETECT_MODE, mode as u32);
        w.update_mode_effects(c)?;
    }
    Ok(())
}

pub fn set_stealth_mode<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature, mode: u8, argument: u32) -> Answer<()> {
    if w.creature_field(c, field::STEALTH_MODE) as u8 != mode {
        w.set_creature_field(c, field::STEALTH_MODE, mode as u32);
        w.set_creature_field(c, field::STEALTH_ARGUMENT, argument);
        w.update_mode_effects(c)?;
    }
    Ok(())
}

// --- the hostile actions ----------------------------------------------------------------------

/// : the runs of one group id in the queue (0 for an empty queue).
pub fn group_runs(nodes: &[QueueNode]) -> u32 {
    let Some(first) = nodes.first() else { return 0 };
    let mut group = first.group;
    let mut runs = 1;
    for n in nodes {
        if n.group != group {
            group = n.group;
            runs += 1;
        }
    }
    runs
}

/// : the first node of the n-th run (0: the head); None past the runs.
pub fn run_start(nodes: &[QueueNode], n: u32) -> Option<usize> {
    let first = nodes.first()?;
    if n == 0 {
        return Some(0);
    }
    let mut group = first.group;
    let mut runs = 0;
    for (i, node) in nodes.iter().enumerate() {
        if node.group != group {
            group = node.group;
            runs += 1;
        }
        if runs == n {
            return Some(i);
        }
    }
    None
}

/// : over the first run of the group from the head, the last node whose type
/// a script sees (its type's low word, 0xffff for none).
pub fn last_visible<Q: ActionGroups + ?Sized>(q: &Q, nodes: &[QueueNode], group: u16) -> (u16, Option<usize>) {
    let mut found = (0xffff, None);
    let mut seen = false;
    for (i, node) in nodes.iter().enumerate() {
        if node.group == group {
            seen = true;
            if q.script_visible(node.kind) {
                found = (node.kind as u16, Some(i));
            }
        } else if seen {
            break;
        }
    }
    found
}

/// The action types ClearHostileActionsVersus looks at and the parameter its target is in: an
/// attack, a cast and an item's cast.
fn hostile_target(node: &QueueNode) -> Option<u32> {
    match node.kind {
        0xc => Some(node.word(0)),
        0xf => Some(node.word(5)),
        0x2e => Some(node.word(3)),
        _ => None,
    }
}

pub fn clear_hostile_actions_versus<Q: ActionGroups + ?Sized>(q: &mut Q, versus: Option<u32>) -> Answer<()> {
    let runs = group_runs(&q.nodes()?);
    let mut i = 0;
    while i < runs {
        let nodes = q.nodes()?;
        if let Some(at) = run_start(&nodes, i) {
            let group = nodes[at].group;
            if let (kind, Some(n)) = last_visible(q, &nodes, group)
                && kind != 0xffff
                && let Some(target) = hostile_target(&nodes[n])
                && versus.is_none_or(|v| v == target)
            {
                q.remove_group(group)?;
                i = 0;
            }
        }
        i += 1;
    }
    Ok(())
}

fn fights<W: Fields + ?Sized>(w: &W, other: W::Creature, own: u32) -> bool {
    [cf::LAST_ATTACK_TARGET, cf::ATTACK_TARGET, cf::SECOND_TARGET, cf::FIELD_56C, field::LAST_HOSTILE].iter().any(|&f| w.creature_field(other, f) == own)
}

/// What and do to a creature `other` fighting `c`: SetCombatState(0, 1
/// 0) on it, SetLastHostileActor(INVALID, 1) when `c` is its last hostile actor, and its queue's
/// actions against `c` taken off (ClearHostileActionsVersus(c) on `other`).
fn let_go<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature, other: W::Creature) -> Answer<()> {
    let own = w.creature_id(c);
    set_combat_state(w, other, 0, 1, 0)?;
    if w.creature_field(other, field::LAST_HOSTILE) == own {
        w.set_creature_field(other, field::LAST_HOSTILE, INVALID_OBJECT);
    }
    w.clear_hostile_actions(other, Some(own))
}

/// : every creature of the area's list fighting this one lets go of it
/// (`let_go`). Nothing for a creature in no area.
pub fn release_attackers<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature) -> Answer<()> {
    if w.area_of(c)? == 0 {
        return Ok(());
    }
    let own = w.creature_id(c);
    for id in w.area_objects(c)? {
        if let Some(other) = w.creature_by_object_id(id)?
            && fights(w, other, own)
        {
            let_go(w, c, other)?;
        }
    }
    Ok(())
}

pub fn release_attacker<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature, id: u32) -> Answer<()> {
    let own = w.creature_id(c);
    if let Some(other) = w.creature_by_object_id(id)?
        && fights(w, other, own)
    {
        let_go(w, c, other)?;
    }
    Ok(())
}

pub fn cancel_combat<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature, flag: u32) -> Answer<()> {
    w.clear_all_actions(c, 1)?;
    set_combat_state(w, c, 0, 1, 0)?;
    w.set_creature_field(c, field::LAST_HOSTILE, INVALID_OBJECT);
    w.clear_hostile_actions(c, None)?;
    w.end_combat_round(c, flag)?;
    let r = w.combat_round(c).need()?;
    w.round_set(r, RoundValue::EngagedTarget, INVALID_OBJECT);
    w.client_combat_mode_off(c)
}

// --- the round's pending actions and the GUI's timing bar ------------------------------------

/// : the attack slots of the action bar it fills - none (its loop runs to
/// 0); answers 0.
pub fn attack_slots() -> i32 {
    0
}

/// CSWSCombatRound::GetSpellActionPending: an action of kind 2 is due (its +0 at most
/// the timer ).
fn spell_action_pending<W: CombatWorld + StateCalls + ?Sized>(w: &W, r: W::Round) -> Answer<bool> {
    let timer = w.round_get(r, RoundValue::Timer) as i32;
    Ok(w.round_actions(r)?.iter().any(|a| a.due <= timer && a.kind == 2))
}

/// CSWSCreature::RemoveSpellActionFromRound: with a spell action due, the
/// round's RemoveSpellAction.
pub fn remove_spell_action_from_round<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature) -> Answer<()> {
    let r = w.combat_round(c).need()?;
    if spell_action_pending(w, r)? {
        w.round_actions_remove_kind(r, 2)?;
    }
    Ok(())
}

pub fn process_pending_combat_actions<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature) -> Answer<()> {
    let r = w.combat_round(c).need()?;
    let actions = w.round_actions(r)?;
    let timer = w.round_get(r, RoundValue::Timer) as i32;
    if actions.first().is_none_or(|a| a.due > timer) {
        return Ok(());
    }
    let mut index = 0;
    for a in actions {
        let mut taken = false;
        if matches!(a.kind, 6 | 7) {
            let raw = a.raw.as_deref().need()?;
            let word = |offset: usize| raw[offset / 4];
            let item = word(0x14);
            if w.item_exists(item)? {
                if a.kind == 6 {
                    w.add_equip_actions(c, item, word(0x1c), word(0x54), word(0x84))?;
                } else {
                    w.add_unequip_actions(c, item, word(0x20), word(0x54))?;
                }
                taken = true;
            }
        }
        if taken {
            w.remove_round_action(r, index)?;
        } else {
            index += 1;
        }
    }
    Ok(())
}

pub fn start_gui_timing_bar<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature, ms: u32, kind: u8) -> Answer<()> {
    if w.creature_field(c, field::PC) == 1 {
        w.gui_timing_event(c, 1, kind, ms)?;
    }
    Ok(())
}

pub fn stop_gui_timing_bar<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature) -> Answer<()> {
    if w.creature_field(c, field::PC) == 1 {
        w.gui_timing_event(c, 0, 0, 0)?;
    }
    Ok(())
}

// --- the creatures attacking this one ---------------------------------------------------------

pub fn first_attacker<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature) -> Answer<u32> {
    if w.area_of(c)? == 0 {
        return Ok(INVALID_OBJECT);
    }
    let own = w.creature_id(c);
    let mut list = Vec::new();
    for id in w.area_objects(c)? {
        if let Some(other) = w.creature_by_object_id(id)?
            && w.creature_field(other, cf::ATTACK_TARGET) == own
        {
            list.push(id);
        }
    }
    let first = list.first().copied();
    w.set_attackers(c, Some(list))?;
    Ok(match first {
        Some(id) => {
            w.set_creature_field(c, field::ATTACKERS_CURSOR, 1);
            id
        }
        None => INVALID_OBJECT,
    })
}

/// : the list's next id (the cursor moves on), OBJECT_INVALID past its end
/// or without a list.
pub fn next_attacker<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature) -> Answer<u32> {
    let Some(list) = w.attackers(c)? else { return Ok(INVALID_OBJECT) };
    let cursor = w.creature_field(c, field::ATTACKERS_CURSOR) as i32;
    if cursor < list.len() as i32 {
        w.set_creature_field(c, field::ATTACKERS_CURSOR, (cursor + 1) as u32);
        return Ok(list[cursor as usize]);
    }
    Ok(INVALID_OBJECT)
}

/// : a list there
/// is freed, and the cursor 0.
pub fn free_attackers<W: CombatWorld + StateCalls + ?Sized>(w: &mut W, c: W::Creature) -> Answer<()> {
    if w.attackers(c)?.is_some() {
        w.set_attackers(c, None)?;
        w.set_creature_field(c, field::ATTACKERS_CURSOR, 0);
    }
    Ok(())
}

/// CSWSCreature::IsCreature: the first letter of appearance.2da's MODELTYPE for the
/// creature's row is S or L (either case); an empty cell's first character is 0.
pub fn is_creature<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<bool> {
    let row = w.appearance_row(c)?;
    let text = w.string_entry(Table::Appearance, row as i32, c"MODELTYPE")?;
    Ok(matches!(text.first(), Some(b'S' | b'L' | b's' | b'l')))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatureStatsDump {
    pub full_name: String,
    pub is_pc: &'static str,
    pub strength: u8,
    pub intelligence: u8,
    pub wisdom: u8,
    pub dexterity: u8,
    pub constitution: u8,
    pub charisma: u8,
}

pub fn dump_creature_stats<W: tsl_rules::World + ?Sized>(
    w: &W,
    c: W::Creature,
    full_name: impl FnOnce(W::Stats) -> String,
) -> Answer<CreatureStatsDump> {
    use tsl_rules::{Ability, stats};
    let s = w.creature_stats(c).need()?;
    let full_name = full_name(s);
    let is_pc = if w.is_pc(s) != 0 { "TRUE" } else { "FALSE" };
    let strength = stats::ability_score(w, s, Ability::Str)?;
    let intelligence = stats::ability_score(w, s, Ability::Int)?;
    let wisdom = stats::ability_score(w, s, Ability::Wis)?;
    let dexterity = stats::ability_score(w, s, Ability::Dex)?;
    let constitution = stats::ability_score(w, s, Ability::Con)?;
    let charisma = stats::ability_score(w, s, Ability::Cha)?;
    Ok(CreatureStatsDump { full_name, is_pc, strength, intelligence, wisdom, dexterity, constitution, charisma })
}

pub fn inner_word_at_4(inner_words: &[u32]) -> Option<u32> {
    inner_words.get(1).copied()
}

/// The `CExoLinkedList<T>::GetTailPos` role of on a Rust slice.
pub fn linked_list_tail<T>(items: &[T]) -> Option<usize> {
    items.len().checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_byte_setter_checks_its_index() {
        // : 0 <= index < 0x20 (jl both ways: signed).
        let mut f = [7u8; 0x20];
        set_flag_byte(&mut f, 8, 0);
        set_flag_byte(&mut f, 0x1f, 3);
        set_flag_byte(&mut f, 0x20, 9);
        set_flag_byte(&mut f, -1, 9);
        assert_eq!((f[8], f[0x1f], f[0], f.iter().filter(|&&b| b == 9).count()), (0, 3, 7, 0));
    }

    fn n(kind: u32, group: u16, words: &[u32]) -> QueueNode {
        QueueNode { kind, group, words: words.to_vec() }
    }

    struct Queue {
        nodes: Vec<QueueNode>,
        removed: Vec<u16>,
    }

    impl ActionGroups for Queue {
        fn nodes(&self) -> Answer<Vec<QueueNode>> {
            Ok(self.nodes.clone())
        }
        fn remove_group(&mut self, group: u16) -> Answer<()> {
            self.removed.push(group);
            self.nodes.retain(|n| n.group != group);
            Ok(())
        }
        /// The script-visible types of tsl-nwscript's table this test needs: move 1, attack 0xc,
        /// cast 0xf, item cast 0x2e; 0x3f (the combat action) isn't.
        fn script_visible(&self, kind: u32) -> bool {
            matches!(kind, 1 | 0xc | 0xf | 0x2e)
        }
    }

    #[test]
    fn the_queue_is_walked_by_runs_of_one_group() {
        let nodes = vec![n(1, 5, &[]), n(0xc, 5, &[]), n(0xf, 6, &[]), n(1, 5, &[])];
        assert_eq!(group_runs(&nodes), 3);
        assert_eq!(group_runs(&[]), 0);
        assert_eq!([0, 1, 2, 3].map(|i| run_start(&nodes, i)), [Some(0), Some(2), Some(3), None]);
    }

    #[test]
    fn hostile_actions_against_the_creature_lose_their_group_and_the_walk_restarts_at_the_second_run() {
        // Run 0 (group 5): an attack on 0x10 (word 0); run 1 (group 6): a cast on 0x20 (word 5);
        // run 2 (group 7): an item cast on 0x10 (word 3); run 3 (group 8): a move. Against 0x10:
        // group 5 goes (the walk starts again at index 1: group 7, now the second run), then 7.
        let mut q = Queue {
            nodes: vec![n(0x3f, 5, &[]), n(0xc, 5, &[0x10]), n(0xf, 6, &[0, 0, 0, 0, 0, 0x20]), n(0x2e, 7, &[0, 0, 0, 0x10]), n(1, 8, &[0x10])],
            removed: Vec::new(),
        };
        clear_hostile_actions_versus(&mut q, Some(0x10)).unwrap();
        assert_eq!(q.removed, [5, 7]);
        assert_eq!(q.nodes.iter().map(|x| x.group).collect::<Vec<_>>(), [6, 8]);
        // Against nobody every hostile one goes; the restart at 1 skips the new head: with the
        // attack's group gone the cast (now the head) stays.
        let mut q = Queue { nodes: vec![n(0xc, 1, &[3]), n(0xf, 2, &[0, 0, 0, 0, 0, 4]), n(1, 3, &[])], removed: Vec::new() };
        clear_hostile_actions_versus(&mut q, None).unwrap();
        assert_eq!(q.removed, [1]);
        assert_eq!(q.nodes.iter().map(|x| x.group).collect::<Vec<_>>(), [2, 3]);
    }

    #[test]
    fn a_runs_last_visible_action_is_the_one_looked_at() {
        // : the last visible type of the group's first run; 0x3f is invisible.
        let q = Queue { nodes: vec![], removed: vec![] };
        let nodes = vec![n(0xc, 4, &[9]), n(0x3f, 4, &[]), n(1, 4, &[]), n(0xc, 5, &[]), n(0xc, 4, &[])];
        assert_eq!(last_visible(&q, &nodes, 4), (1, Some(2)));
        assert_eq!(last_visible(&q, &[n(0x3f, 4, &[])], 4), (0xffff, None));
    }

    #[test]
    fn the_kind_against_another_is_1_for_the_one_it_fights() {
        assert_eq!(kind_against(7, 7, 0x7f00_0000), 1);
        assert_eq!(kind_against(7, 3, 7), 1);
        assert_eq!(kind_against(7, 3, 4), 2);
    }

    #[test]
    fn the_warning_line_is_the_format_at_0x99554c() {
        // No object for the master's id: the tag local stays empty; a found object's empty tag is
        // "NULL".
        assert_eq!(combat_end_warning(0x12, "n_sith", 1500, 3000, 1, 0, 0x7f00_0000, None), "WARNING:  12 n_sith 1500 3000 1 0 7f000000  0");
        assert_eq!(combat_end_warning(0x12, "n_sith", 1500, 3000, 1, 0, 0x40, Some("")), "WARNING:  12 n_sith 1500 3000 1 0 40 NULL 0");
        assert_eq!(combat_end_warning(0x12, "", 0, 3000, 0, 1, 0x40, Some("p_atton")), "WARNING:  12  0 3000 0 1 40 p_atton 0");
    }

    #[test]
    fn the_mode_activities_are_expected_bits() {
        assert_eq!(MODE_ACTIVITIES.map(|m| m.1), [0x400, 0x100, 0x200, 0x800, 0x1000, 0x2000]);
        assert_eq!(attack_slots(), 0);
    }


}
