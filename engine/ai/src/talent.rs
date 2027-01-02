//! The rolls are the CRT's rand on the seed passed in; the seed after comes back. Where the
//! game would go on to something not standalone (a skill talent; an area with alignment zones; the
//! items' cast-spell properties, where the implementation can't list them), the
//! answer is `Left` and nothing the game can see was rolled.

use tsl_rules::dice::rand_step;
use tsl_rules::stats::{can_cast_as_class, feat_remaining_uses, force_body_cost, force_point_cost, has_feat, has_spell, spell_like_ready};
use tsl_rules::tables::{feat, is_jedi};
use tsl_rules::{Ability, Answer, FeatList, Handles, Left, Need, World};

/// An invalid talent's type and id.
pub const TALENT_INVALID: i32 = -1;
/// Talent kinds.
pub const SPELL: i32 = 0;
pub const FEAT: i32 = 1;
pub const SKILL: i32 = 2;
/// Force Body (effect 110): part of a power's cost is paid in hit points.
const EFFECT_FORCE_BODY: u16 = 110;
/// The picker's rolls before it gives up (the game rolls until both sides are tried, which two
/// rolls in a row normally do).
const MAX_ROLLS: usize = 32;

/// What the talent choice reads that tsl-rules' traits don't hold.
pub trait TalentFacts: Handles {
    /// CSWSCreature : the kinds of talent it may use (bit 3, 8: spells); with bits 1 and
    /// 2 (6) set, GetIsDead isn't asked.
    fn talent_flags(&self, c: Self::Creature) -> u16;
    /// CSWSObject::GetArea isn't null.
    fn in_area(&self, c: Self::Creature) -> Answer<bool>;
    fn spell_category(&self, spell: Self::Spell) -> i32;
    fn spell_rank(&self, spell: Self::Spell) -> i32;
    fn feat_category(&self, feat: Self::Feat) -> i32;
    fn feat_rank(&self, feat: Self::Feat) -> i32;
    /// on the stats: not excluded by the talent's row of
    /// spells.2da (kind 0) or feat.2da (kind 1) - `included_by` over the "Exclusion" entry.
    fn talent_included(&self, s: Self::Stats, kind: i32, id: i32, inclusion: i32) -> Answer<bool>;
    /// Whether the lists the choice walks can be walked (the adapter's check: the spell-like
    /// abilities, each class's known powers, the feat list and the creature's effects hold
    /// what their counts say). Left otherwise, before anything is read through them.
    fn lists_readable(&self, s: Self::Stats) -> Answer<()>;
    /// The active cast-spell properties (type 10) of the creature's equipped items, in the order
    /// the item side of the choice and HasTalent walk them (the
    /// slots 0-19, each item's active list in order), each already past the item-level tests:
    /// the property is useable and its upgrade slot (if it needs one) is filled. Left where the
    /// implementation can't tell (the default).
    fn equipped_casts(&self, _c: Self::Creature) -> Answer<Vec<CastProperty>> {
        Err(Left)
    }
    /// The same for the creature's inventory (the party's items for a party
    /// member), in list order: an item that can't be equipped (EquipableSlots 0), its property
    /// useable or the item still charged, its upgrade slot filled.
    fn repository_casts(&self, _c: Self::Creature) -> Answer<Vec<CastProperty>> {
        Err(Left)
    }
    /// Whether `c`'s currently equipped armor restricts casting Force power `spell`.
    /// Defaults to `Ok(false)` when the environment does not supply armor restriction metadata.
    fn spell_restricted_by_armor(&self, _c: Self::Creature, _spell: Self::Spell) -> Answer<bool> {
        Ok(false)
    }
}

/// An item's cast-spell property: its spell (the property's subtype), the item's id and the
/// property's index in the item's active list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CastProperty {
    pub spell: u16,
    pub item: u32,
    pub property: i32,
}

/// : whether one of the creature's items casts the spell: the equipped items first
/// returning 1 at the first match before the repository is walked (so a repository the
/// implementation can't give doesn't matter then).
fn items_have_spell<W: World + TalentFacts + ?Sized>(w: &W, c: W::Creature, spell: i32) -> Answer<bool> {
    if w.equipped_casts(c)?.iter().any(|p| i32::from(p.spell) == spell) {
        return Ok(true);
    }
    Ok(w.repository_casts(c)?.iter().any(|p| i32::from(p.spell) == spell))
}

/// over an "Exclusion" entry (None when the row or column isn't there): excluded
/// when it is found and isn't 0. The inclusion argument the scripts pass changes nothing (the
/// game tests `entry!= 0 || inclusion!= 0` after `entry!= 0`).
pub fn included_by(exclusion: Option<i32>) -> bool {
    !matches!(exclusion, Some(v) if v != 0)
}

/// : a category matches a request nibble by nibble; a nibble of 0xF is any.
pub fn category_matches(category: i32, request: i32) -> bool {
    [0xf000, 0xf00, 0xf0, 0xf].into_iter().all(|mask| {
        let want = request & mask;
        want == mask || want == category & mask
    })
}

/// rand & 0x80000001, with the CRT's fix for a negative remainder (rand never is).
fn rand_side(value: i32) -> i32 {
    let mut bits = (value as u32) & 0x8000_0001;
    if (bits as i32) < 0 {
        bits = (bits.wrapping_sub(1) | 0xffff_fffe).wrapping_add(1);
    }
    bits as i32
}

/// Whether a talent's rank/CR satisfies `cr_max` (`-1` means unrestricted).
fn rank_within_cap(rank: i32, cr_max: i32) -> bool {
    cr_max == -1 || rank <= cr_max
}

/// How a talent that passes joins the list one rand then indexes.
#[derive(Clone, Copy)]
enum Retain {
    /// A CR cap of -1: every match.
    All,
    /// Best selection: keep the highest rank/CR candidates (ties kept; best starts at -100).
    Highest,
}

fn retain(chosen: &mut Vec<i32>, best: &mut i32, rank: i32, id: i32, how: Retain) {
    match how {
        Retain::All => chosen.push(id),
        Retain::Highest if rank > *best => {
            chosen.clear();
            chosen.push(id);
            *best = rank;
        }
        Retain::Highest if rank == *best => chosen.push(id),
        _ => {}
    }
}

/// One rand % count over the list (no roll for an empty list).
fn choose(seed: u32, chosen: &[i32]) -> Option<(u32, i32)> {
    let count = i32::try_from(chosen.len()).ok().filter(|&n| n > 0)?;
    let (seed, roll) = rand_step(seed);
    chosen.get((roll % count) as usize).copied().map(|id| (seed, id))
}

/// What one side found: a talent (kind, id) with the seed after its roll, or nothing (the seed
/// as it was).
enum Found {
    Talent(i32, i32, u32),
    /// A spell the creature casts itself: a spell-like ability (class 0xfe, the ability's level
    /// byte) or a Jedi class's power (the class slot, caster level 0xff).
    Cast { spell: i32, class: u8, level: u8, seed: u32 },
    /// A spell from an item's cast-spell property: the item and the property's index.
    Item { spell: i32, item: u32, property: i32, seed: u32 },
    Miss(u32),
}

/// What GetCreatureTalentBest asks (GetCreatureTalentRandom: no CR cap, no exclusion).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub category: i32,
    pub cr_max: i32,
    pub inclusion: i32,
    pub exclude_type: i32,
    pub exclude_id: i32,
}

impl Request {
    pub fn best(category: i32, cr_max: i32, inclusion: i32, exclude_type: i32, exclude_id: i32) -> Request {
        Request { category, cr_max, inclusion, exclude_type, exclude_id }
    }

    pub fn random(category: i32, inclusion: i32) -> Request {
        Request { category, cr_max: -1, inclusion, exclude_type: TALENT_INVALID, exclude_id: TALENT_INVALID }
    }
}

/// HasTalent on a creature's stats: nothing for the dead (unless the creature's
/// flags spare it the question) or a party member at 0 hit points; a spell through any class -
/// a Jedi class by knowing and paying it, another also by a ready spell-like ability - when the
/// creature may use spells - or an item of its casts; a feat
/// had with uses left. Left: a skill.
pub fn has_talent<W: World + TalentFacts + ?Sized>(w: &W, s: W::Stats, kind: i32, id: i32) -> Answer<bool> {
    if kind == TALENT_INVALID || id == TALENT_INVALID {
        return Ok(false);
    }
    let creature = w.stats_creature(s).need()?;
    w.lists_readable(s)?;
    let flags = w.talent_flags(creature);
    let gone = (flags & 6 != 6 && w.dead(creature)?) || (w.party_member(creature) != 0 && w.current_hit_points(creature)? <= 0);
    if gone {
        return Ok(false);
    }
    match kind {
        SPELL => {
            let Some(spell) = w.spell(id) else {
                return Ok(false);
            };
            let (mut has, mut unknown) = (false, false);
            // 1. Class Force powers (if not restricted by equipped armor).
            let armor_blocked = w.spell_restricted_by_armor(creature, spell)?;
            if !armor_blocked {
                for slot in 0..w.class_count(s) {
                    match (|| -> Answer<bool> { Ok(has_spell(w, s, 0, id, true)? && can_cast_as_class(w, s, id, slot)?) })() {
                        Ok(true) => {
                            has = true;
                            break;
                        }
                        Ok(false) => {}
                        Err(Left) => unknown = true,
                    }
                }
            }
            // 2. Spell-like abilities (available regardless of Jedi vs non-Jedi classes).
            if !has {
                match spell_like_ready(w, s, id) {
                    Ok(true) => has = true,
                    Ok(false) => {}
                    Err(Left) => unknown = true,
                }
            }
            // 3. Item cast-spell properties (shields, medpacs, grenades, stims — available to pure-class Jedi too).
            if !has {
                match items_have_spell(w, creature, id) {
                    Ok(true) => has = true,
                    Ok(false) => {}
                    Err(Left) => unknown = true,
                }
            }
            if !has && unknown {
                return Err(Left);
            }
            Ok(has && flags & 8 == 8)
        }
        FEAT => Ok(has_feat(w, s, id as u16) && feat_remaining_uses(w, s, id as u16)? != 0),
        SKILL => Err(Left),
        _ => Ok(false),
    }
}

/// the gate on a spell talent: not the excluded id, HasTalent, and the category
/// when the creature is in an area.
fn spell_gated<W: World + TalentFacts + ?Sized>(w: &W, s: W::Stats, c: W::Creature, id: i32, spell: W::Spell, category: i32, exclude: i32) -> Answer<bool> {
    if id == exclude || !has_talent(w, s, SPELL, id)? {
        return Ok(false);
    }
    Ok(!(w.in_area(c)? && !category_matches(w.spell_category(spell), category)))
}

/// : the ready spell-like abilities.
fn pick_spell_like<W: World + TalentFacts + ?Sized>(w: &W, s: W::Stats, c: W::Creature, r: &Request, exclude: i32, seed: u32) -> Answer<Found> {
    let count = w.spell_like_count(s).need()?;
    if count < 0 {
        return Err(Left);
    }
    let how = if r.cr_max == -1 { Retain::All } else { Retain::Highest };
    let (mut chosen, mut best) = (Vec::new(), -100);
    // The game keeps the spells and their level bytes in two lists side by side; the index
    // into the entries stands for both here.
    for i in 0..count as usize {
        let entry = w.spell_like(s, i);
        if entry.ready == 0 {
            continue;
        }
        let Some(spell) = w.spell(entry.spell) else { continue };
        let rank = w.spell_rank(spell);
        if !rank_within_cap(rank, r.cr_max) || !spell_gated(w, s, c, entry.spell, spell, r.category, exclude)? || !w.talent_included(s, SPELL, entry.spell, r.inclusion)? {
            continue;
        }
        retain(&mut chosen, &mut best, rank, i as i32, how);
    }
    Ok(match choose(seed, &chosen) {
        Some((seed, at)) => {
            let entry = w.spell_like(s, at as usize);
            Found::Cast { spell: entry.spell, class: CLASS_SPELL_LIKE, level: entry.uses, seed }
        }
        None => Found::Miss(seed),
    })
}

/// The picker's cost check for a known power: cost (including alignment-zone modifier) against
/// Force points; under Force Body uses the shared `force_body_cost` split while leaving at least 1 HP.
pub fn power_affordable<W: World + TalentFacts + ?Sized>(w: &W, s: W::Stats, c: W::Creature, spell: W::Spell) -> Answer<bool> {
    let zone = w.alignment_zone(c)?;
    let cost = force_point_cost(w, spell, w.alignment(s) as i32, w.party_member(c) != 0, zone, w.active_form(c), w.ability_modifier(s, Ability::Cha))?;
    let points = w.force_points(s) as i32 + w.force_points_bonus(s) as i32;
    let force_body = (0..w.effect_count(c).max(0) as usize).map(|i| w.effect(c, i)).find(|&e| w.effect_type(e) == EFFECT_FORCE_BODY).map(|e| w.effect_int(e, 0));
    match force_body {
        None | Some(-1) => Ok(cost <= points),
        Some(level) => {
            let (fp_cost, hp_cost) = force_body_cost(cost, level);
            Ok(fp_cost <= points && w.current_hit_points(c)? as i32 - hp_cost >= 1)
        }
    }
}

/// for one class slot: its known powers the creature can afford, filtered by CR cap, exclusion
/// bitmask, and equipped armor restrictions, keeping the highest rank when `cr_max != -1`.
fn pick_class_powers<W: World + TalentFacts + ?Sized>(w: &W, s: W::Stats, c: W::Creature, slot: u8, r: &Request, exclude: i32, seed: u32) -> Answer<Found> {
    let how = if r.cr_max == -1 { Retain::All } else { Retain::Highest };
    let (mut chosen, mut best) = (Vec::new(), -100);
    for i in 0..w.known_count(s, slot, 0) {
        let id = w.known(s, slot, 0, i);
        let Some(spell) = w.spell(id) else { continue };
        let rank = w.spell_rank(spell);
        if !rank_within_cap(rank, r.cr_max)
            || w.spell_restricted_by_armor(c, spell)?
            || !w.talent_included(s, SPELL, id, r.inclusion)?
            || !power_affordable(w, s, c, spell)?
            || !spell_gated(w, s, c, id, spell, r.category, exclude)?
        {
            continue;
        }
        retain(&mut chosen, &mut best, rank, id, how);
    }
    Ok(match choose(seed, &chosen) {
        Some((seed, id)) => Found::Cast { spell: id, class: slot, level: 0xff, seed },
        None => Found::Miss(seed),
    })
}

/// the item side: the creature's equipped items' cast-spell properties through the
/// spell gate and the exclusion cell, then its inventory's through the category, exclusion and CR
/// cap; with a CR cap the highest rank (ties kept) and without one all of them; one rand % count
/// picks. The talent is the spell with the item and property it came from.
fn pick_items<W: World + TalentFacts + ?Sized>(w: &W, s: W::Stats, c: W::Creature, r: &Request, exclude: i32, seed: u32) -> Answer<Found> {
    let how = if r.cr_max == -1 { Retain::All } else { Retain::Highest };
    let (equipped, repository) = (w.equipped_casts(c)?, w.repository_casts(c)?);
    let mut all: Vec<CastProperty> = Vec::new();
    let (mut chosen, mut best) = (Vec::new(), -100);
    for (p, equipped) in equipped.iter().map(|p| (p, true)).chain(repository.iter().map(|p| (p, false))) {
        let id = i32::from(p.spell);
        let Some(spell) = w.spell(id) else { continue };
        let rank = w.spell_rank(spell);
        if !rank_within_cap(rank, r.cr_max) {
            continue;
        }
        let passes = if equipped {
            spell_gated(w, s, c, id, spell, r.category, exclude)? && w.talent_included(s, SPELL, id, r.inclusion)?
        } else {
            id != exclude && category_matches(w.spell_category(spell), r.category) && w.talent_included(s, SPELL, id, r.inclusion)?
        };
        if !passes {
            continue;
        }
        retain(&mut chosen, &mut best, rank, all.len() as i32, how);
        all.push(*p);
    }
    Ok(match choose(seed, &chosen) {
        Some((seed, at)) => {
            let p = all[at as usize];
            Found::Item { spell: i32::from(p.spell), item: p.item, property: p.property, seed }
        }
        None => Found::Miss(seed),
    })
}

/// The spell side: the spell-like abilities, then each Jedi class's powers, then
/// the items'.
fn pick_spells<W: World + TalentFacts + ?Sized>(w: &W, s: W::Stats, c: W::Creature, r: &Request, exclude: i32, seed: u32) -> Answer<Found> {
    if let found @ Found::Cast { .. } = pick_spell_like(w, s, c, r, exclude, seed)? {
        return Ok(found);
    }
    let mut seed = seed;
    for slot in 0..w.class_count(s) {
        if !is_jedi(w.slot_class(s, slot) as i32) {
            continue;
        }
        match pick_class_powers(w, s, c, slot, r, exclude, seed)? {
            found @ Found::Cast { .. } => return Ok(found),
            Found::Miss(next) => seed = next,
            Found::Talent(..) | Found::Item { .. } => unreachable!("a class's powers are casts"),
        }
    }
    pick_items(w, s, c, r, exclude, seed)
}

/// The feat side: the creature's own feat list (not the bonus feats).
fn pick_feats<W: World + TalentFacts + ?Sized>(w: &W, s: W::Stats, r: &Request, exclude: i32, seed: u32) -> Answer<Found> {
    let how = if r.cr_max == -1 { Retain::All } else { Retain::Highest };
    let (mut chosen, mut best) = (Vec::new(), -100);
    let count = w.feat_list_len(s, FeatList::Feats);
    if count < 0 {
        return Err(Left);
    }
    for i in 0..count as usize {
        let id = w.feat_list_at(s, FeatList::Feats, i);
        let Some(def) = feat(w, id)? else { continue };
        let rank = w.feat_rank(def);
        if !rank_within_cap(rank, r.cr_max) || !category_matches(w.feat_category(def), r.category) || !w.talent_included(s, FEAT, id as i32, r.inclusion)? || exclude == id as i32 {
            continue;
        }
        if !has_talent(w, s, FEAT, id as i32)? {
            continue;
        }
        retain(&mut chosen, &mut best, rank, id as i32, how);
    }
    Ok(match choose(seed, &chosen) {
        Some((seed, id)) => Found::Talent(FEAT, id, seed),
        None => Found::Miss(seed),
    })
}

/// A talent picked: its kind and id (both -1 for none), rand's seed after, and for a spell an
/// item gave (kind 0) the item's id and the property's index in its active list (OBJECT_INVALID
/// and -1 otherwise, CScriptTalent's constructor's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picked {
    pub kind: i32,
    pub id: i32,
    pub seed: u32,
    pub item: u32,
    pub property: i32,
    /// CScriptTalent +8 (MultiClass) and (CasterLevel), as out-values
    /// leave them (both start at 0xff): a spell-like ability's 0xfe and its level byte, a Jedi
    /// class's power its class slot and 0xff; 0xff and 0xff for a feat, an item's spell or none.
    pub class: u8,
    pub caster_level: u8,
}

/// A spell-like ability's class (CScriptTalent MultiClass).
pub const CLASS_SPELL_LIKE: u8 = 0xfe;

impl Picked {
    fn plain(kind: i32, id: i32, seed: u32) -> Picked {
        Picked { kind, id, seed, item: 0x7f00_0000, property: -1, class: 0xff, caster_level: 0xff }
    }
}

/// for a creature: each rand picks a side not tried yet (0 the spells, 1 the
/// feats); the first side that finds one wins, and with both tried there is none. Excluding
/// every feat (exclude type 1, id -1) marks the spell side tried too, as the game does.
pub fn pick_talent<W: World + TalentFacts + ?Sized>(w: &W, c: W::Creature, r: &Request, seed: u32) -> Answer<Picked> {
    let s = w.creature_stats(c).need()?;
    w.lists_readable(s)?;
    let (mut seed, mut spells_tried, mut feats_tried) = (seed, false, false);
    for _ in 0..MAX_ROLLS {
        if spells_tried && feats_tried {
            return Ok(Picked::plain(TALENT_INVALID, TALENT_INVALID, seed));
        }
        let (next, roll) = rand_step(seed);
        seed = next;
        match rand_side(roll) {
            0 if !spells_tried => {
                let exclude = if r.exclude_type == SPELL { r.exclude_id } else { TALENT_INVALID };
                match pick_spells(w, s, c, r, exclude, seed)? {
                    Found::Talent(kind, id, seed) => return Ok(Picked::plain(kind, id, seed)),
                    Found::Item { spell, item, property, seed } => return Ok(Picked { kind: SPELL, id: spell, seed, item, property, class: 0xff, caster_level: 0xff }),
                    Found::Cast { spell, class, level, seed } => return Ok(Picked { class, caster_level: level, ..Picked::plain(SPELL, spell, seed) }),
                    Found::Miss(next) => {
                        spells_tried = true;
                        seed = next;
                    }
                }
            }
            1 if !feats_tried => {
                if r.exclude_type == FEAT && r.exclude_id == TALENT_INVALID {
                    spells_tried = true;
                }
                let exclude = if r.exclude_type == FEAT { r.exclude_id } else { TALENT_INVALID };
                match pick_feats(w, s, r, exclude, seed)? {
                    Found::Talent(kind, id, seed) => return Ok(Picked::plain(kind, id, seed)),
                    Found::Item { .. } | Found::Cast { .. } => unreachable!("a feat isn't a spell"),
                    Found::Miss(next) => {
                        feats_tried = true;
                        seed = next;
                    }
                }
            }
            _ => {}
        }
    }
    Err(Left)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_match_by_nibble() {
        assert!(category_matches(0x1234, 0xffff));
        assert!(category_matches(0x1234, 0x1fff));
        assert!(category_matches(0x1234, 0xf2f4));
        assert!(!category_matches(0x1234, 0x2fff));
        assert!(!category_matches(0x1234, 0xfff5));
        assert!(category_matches(0x1234, 0x1234));
    }

    #[test]
    fn the_side_is_the_low_bit() {
        assert_eq!(rand_side(0), 0);
        assert_eq!(rand_side(1), 1);
        assert_eq!(rand_side(0x7ffe), 0);
        assert_eq!(rand_side(0x7fff), 1);
    }

    #[test]
    fn an_exclusion_entry_of_zero_or_none_includes() {
        assert!(included_by(None));
        assert!(included_by(Some(0)));
        assert!(!included_by(Some(1)));
        assert!(!included_by(Some(-1)));
    }

    #[test]
    fn the_lists_keep_what_the_game_keeps() {
        let (mut chosen, mut best) = (Vec::new(), -100);
        for (rank, id) in [(3, 1), (5, 2), (5, 3), (4, 4)] {
            retain(&mut chosen, &mut best, rank, id, Retain::Highest);
        }
        assert_eq!(chosen, vec![2, 3]);
        assert_eq!(best, 5);
        let (mut chosen, mut best) = (Vec::new(), -100);
        for (rank, id) in [(3, 1), (-200, 2)] {
            retain(&mut chosen, &mut best, rank, id, Retain::All);
        }
        assert_eq!(chosen, vec![1, 2]);
        assert!(rank_within_cap(18, -1));
        assert!(rank_within_cap(10, 10));
        assert!(!rank_within_cap(12, 10));
    }

    #[test]
    fn one_roll_picks_from_the_list() {
        assert!(choose(7, &[]).is_none());
        let (next, roll) = rand_step(7);
        assert_eq!(choose(7, &[10, 20, 30]), Some((next, [10, 20, 30][(roll % 3) as usize])));
    }

    struct MockTalentWorld {
        class_id: u8,
        known: Vec<i32>,
        spell_ranks: std::collections::HashMap<i32, i32>,
        spell_cats: std::collections::HashMap<i32, i32>,
        spell_costs: std::collections::HashMap<i32, u8>,
        excluded_spells: std::collections::HashSet<i32>,
        armor_blocked: std::collections::HashSet<i32>,
        equipped_casts: Vec<CastProperty>,
        repo_casts: Vec<CastProperty>,
        spell_likes: Vec<tsl_rules::SpellLike>,
        fp: i16,
        hp: i16,
        force_body_level: Option<i32>,
        alignment_zone: i32,
        has_zones: bool,
    }

    impl MockTalentWorld {
        fn jedi() -> Self {
            Self {
                class_id: 3, // Jedi Guardian (pure Jedi)
                known: vec![],
                spell_ranks: std::collections::HashMap::new(),
                spell_cats: std::collections::HashMap::new(),
                spell_costs: std::collections::HashMap::new(),
                excluded_spells: std::collections::HashSet::new(),
                armor_blocked: std::collections::HashSet::new(),
                equipped_casts: vec![],
                repo_casts: vec![],
                spell_likes: vec![],
                fp: 100,
                hp: 50,
                force_body_level: None,
                alignment_zone: 0,
                has_zones: false,
            }
        }
    }

    impl tsl_rules::Handles for MockTalentWorld {
        type Creature = u32;
        type Stats = u32;
        type Object = u32;
        type Effect = u32;
        type Item = u32;
        type BaseItem = u32;
        type Inventory = u32;
        type Round = u32;
        type Attack = u32;
        type Feat = u16;
        type Class = u8;
        type Spell = i32;
        type Property = u32;
        type LevelRecord = u32;
        type Visible = u32;
        type Placeable = u32;
    }

    impl tsl_rules::Tables for MockTalentWorld {
        fn rules(&self) -> Answer<()> { Ok(()) }
        fn feat_count(&self) -> Answer<u16> { Ok(0) }
        fn feat_entry(&self, id: u16) -> u16 { id }
        fn feat_defined(&self, _: u16) -> bool { false }
        fn feat_uses_per_day(&self, _: u16) -> u8 { 0 }
        fn race_count(&self) -> Answer<u8> { Ok(1) }
        fn skill_count(&self) -> Answer<u8> { Ok(8) }
        fn class(&self, id: u8) -> Answer<Option<u8>> { Ok(Some(id)) }
        fn race_adjustment(&self, _: u16, _: Ability) -> Answer<i8> { Ok(0) }
        fn skill_key_ability(&self, _: u16) -> Answer<Option<i32>> { Ok(None) }
        fn skill_flags(&self, _: u16) -> Answer<Option<u32>> { Ok(None) }
        fn spell(&self, id: i32) -> Option<i32> { self.spell_cats.contains_key(&id).then_some(id) }
        fn spell_force_cost(&self, spell: i32) -> u8 { self.spell_costs.get(&spell).copied().unwrap_or(10) }
        fn spell_side(&self, _: i32) -> i8 { 0 }
        fn spell_user_type(&self, _: i32) -> u8 { 1 }
        fn force_adjust(&self, _: i32, _: bool) -> Answer<f32> { Ok(1.0) }
        fn experience_for_level(&self, _: u8) -> Answer<u32> { Ok(0) }
        fn difficulty_option(&self, _: u32, _: u32) -> Answer<u8> { Ok(0) }
        fn autobalance(&self, _: u8, _: &[u8]) -> Answer<f32> { Ok(1.0) }
        fn class_table_byte(&self, _: u8, _: tsl_rules::ClassTable, _: u8) -> u8 { 0 }
        fn class_natural_ac(&self, _: u8, _: u8) -> Option<i8> { None }
        fn class_skill_count(&self, _: u8) -> u16 { 0 }
        fn class_skill(&self, _: u8, _: u16) -> u16 { 0 }
        fn class_skill_value(&self, _: u8, _: u16) -> u32 { 0 }
    }

    impl tsl_rules::CreatureStats for MockTalentWorld {
        fn stats_creature(&self, s: u32) -> Option<u32> { Some(s) }
        fn is_pc(&self, _: u32) -> i32 { 0 }
        fn experience(&self, _: u32) -> u32 { 0 }
        fn class_count(&self, _: u32) -> u8 { 1 }
        fn slot_class(&self, _: u32, _: u8) -> u8 { self.class_id }
        fn slot_level(&self, _: u32, _: u8) -> u8 { 15 }
        fn slot_drained(&self, _: u32, _: u8) -> u8 { 0 }
        fn known_count(&self, _: u32, _: u8, kind: u8) -> u16 { if kind == 0 { self.known.len() as u16 } else { 0 } }
        fn known(&self, _: u32, _: u8, _: u8, i: u16) -> i32 { self.known[i as usize] }
        fn race(&self, _: u32) -> u16 { 6 }
        fn ability_base(&self, _: u32, _: Ability) -> u8 { 10 }
        fn ability_modifier(&self, _: u32, _: Ability) -> i8 { 0 }
        fn ac_part(&self, _: u32, _: tsl_rules::AcPart) -> i8 { 0 }
        fn fixed_attack_bonus(&self, _: u32) -> u8 { 0 }
        fn flat_damage_bonus(&self, _: u32) -> i8 { -1 }
        fn combat_info_byte(&self, _: u32, _: u8) -> u8 { 0 }
        fn base_max_force_points(&self, _: u32) -> i16 { 100 }
        fn force_points(&self, _: u32) -> i16 { self.fp }
        fn force_points_bonus(&self, _: u32) -> u16 { 0 }
        fn first_effect(&self, _: u32, _: tsl_rules::EffectGroup) -> u16 { 0 }
        fn spell_like_count(&self, _: u32) -> Option<i32> { Some(self.spell_likes.len() as i32) }
        fn spell_like(&self, _: u32, i: usize) -> tsl_rules::SpellLike { self.spell_likes[i] }
        fn has_skill_ranks(&self, _: u32) -> bool { false }
        fn skill_rank(&self, _: u32, _: u8) -> i8 { 0 }
        fn armor_check_penalty(&self, _: u32, _: u8) -> i8 { 0 }
        fn alignment(&self, _: u32) -> i16 { 50 }
        fn save_bonus(&self, _: u32, _: tsl_rules::Save) -> i8 { 0 }
        fn feat_list_len(&self, _: u32, _: FeatList) -> i32 { 0 }
        fn feat_list_at(&self, _: u32, _: FeatList, _: usize) -> u16 { 0 }
        fn feat_use_count(&self, _: u32) -> i32 { 0 }
        fn feat_use_feat(&self, _: u32, _: usize) -> u16 { 0 }
        fn feat_use_used(&self, _: u32, _: usize) -> u8 { 0 }
        fn level_record_count(&self, _: u32) -> i32 { 0 }
        fn level_record(&self, _: u32, _: usize) -> Option<u32> { None }
        fn level_record_hit_points(&self, _: u32) -> u8 { 0 }
        fn level_record_force_points(&self, _: u32) -> u8 { 0 }
    }

    impl tsl_rules::Creatures for MockTalentWorld {
        fn creature_stats(&self, c: u32) -> Option<u32> { Some(c) }
        fn creature_id(&self, c: u32) -> u32 { c }
        fn creature_object(&self, c: u32) -> Answer<Option<u32>> { Ok(Some(c)) }
        fn position(&self, _: u32) -> [f32; 3] { [0.0; 3] }
        fn base_max_hit_points(&self, _: u32) -> i16 { 50 }
        fn current_hit_points(&self, _: u32) -> Answer<i16> { Ok(self.hp) }
        fn dead(&self, _: u32) -> Answer<bool> { Ok(false) }
        fn own_max_hit_points(&self, _: u32) -> bool { true }
        fn effect_count(&self, _: u32) -> i32 { i32::from(self.force_body_level.is_some()) }
        fn effect(&self, _: u32, _: usize) -> u32 { 0 }
        fn multiplier_set(&self, _: u32) -> u8 { 0 }
        fn level_at_spawn(&self, _: u32) -> u8 { 1 }
        fn stance(&self, _: u32) -> u8 { 0 }
        fn size(&self, _: u32) -> i32 { 3 }
        fn attack_target(&self, _: u32) -> u32 { 0x7f00_0000 }
        fn attempted_attack_target(&self, _: u32) -> u32 { 0x7f00_0000 }
        fn sight_and_armor_flags(&self, _: u32) -> u8 { 0 }
        fn held_state(&self, _: u32) -> u8 { 0 }
        fn visible_entry(&self, _: u32, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn visible_seen(&self, _: u32) -> bool { false }
        fn combat_round(&self, _: u32) -> Option<u32> { None }
        fn dying(&self, _: u32) -> i32 { 0 }
        fn state_flag(&self, _: u32) -> u8 { 0 }
        fn active_form(&self, _: u32) -> i32 { 0 }
        fn inventory(&self, _: u32) -> Option<u32> { None }
        fn party_member(&self, _: u32) -> i32 { 1 }
        fn force_points_bonus_max(&self, _: u32) -> i32 { 0 }
        fn conversation(&self, _: u32) -> u32 { 0x7f00_0000 }
        fn area_has_alignment_zones(&self, _: u32) -> Answer<bool> { Ok(self.has_zones) }
        fn alignment_zone(&self, _: u32) -> Answer<i32> { Ok(self.alignment_zone) }
        fn object_creature(&self, o: u32) -> Answer<Option<u32>> { Ok(Some(o)) }
        fn effect_type(&self, _: u32) -> u16 { EFFECT_FORCE_BODY }
        fn effect_creator(&self, _: u32) -> u32 { 0 }
        fn effect_spell(&self, _: u32) -> i32 { -1 }
        fn effect_int(&self, _: u32, _: usize) -> i32 { self.force_body_level.unwrap_or(-1) }
    }

    impl tsl_rules::Items for MockTalentWorld {
        fn item_in_slot(&self, _: u32, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn item_base(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn item_base_type(&self, _: u32) -> i32 { 0 }
        fn item_id(&self, i: u32) -> u32 { i }
        fn item_dex_bonus(&self, _: u32) -> i32 { 0 }
        fn item_special(&self, _: u32, _: u8) -> i32 { 0 }
        fn item_upgrades(&self, _: u32) -> u32 { 0 }
        fn property_count(&self, _: u32, _: u8) -> i32 { 0 }
        fn property(&self, _: u32, _: u8, _: usize) -> u32 { 0 }
        fn property_type(&self, _: u32) -> u16 { 0 }
        fn property_subtype(&self, _: u32) -> u16 { 0 }
        fn property_value(&self, _: u32) -> u16 { 0 }
        fn property_upgrade_slot(&self, _: u32) -> u8 { 0xff }
        fn base_field(&self, _: u32, _: tsl_rules::BaseItemField) -> u32 { 0 }
    }

    impl tsl_rules::CombatRounds for MockTalentWorld {
        fn round_creature(&self, _: u32) -> Option<u32> { None }
        fn round_field(&self, _: u32, _: tsl_rules::RoundField) -> u32 { 0 }
        fn attack(&self, _: u32, _: u8) -> u32 { 0 }
        fn attack_kind(&self, _: u32) -> u8 { 0 }
        fn attack_ranged(&self, _: u32) -> i32 { 0 }
        fn attack_special(&self, _: u32) -> u16 { 0 }
        fn note(&self, _: u32, _: tsl_rules::Note) -> u8 { 0 }
        fn set_note(&mut self, _: u32, _: tsl_rules::Note, _: u32) {}
        fn set_offhand_attacks(&mut self, _: u32, _: u32) {}
    }

    impl tsl_rules::Server for MockTalentWorld {
        fn creature_by_id(&self, id: u32) -> Answer<Option<u32>> { Ok(Some(id)) }
        fn item_by_id(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn placeable_by_id(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn placeable_skill_bonus(&self, _: u32) -> i32 { 0 }
        fn pc_level(&self) -> Answer<i32> { Ok(15) }
        fn played_npc(&self) -> Answer<i32> { Ok(-1) }
        fn party_count(&self) -> Answer<i32> { Ok(0) }
        fn party_member_npc(&self, _: usize) -> u32 { 0 }
        fn npc_available(&self, _: u32) -> u32 { 0 }
        fn npc_object(&self, _: u32) -> u32 { 0x7f00_0000 }
        fn client_party_count(&self) -> Answer<i32> { Ok(0) }
        fn client_party_id(&self, _: usize) -> u32 { 0x7f00_0000 }
        fn client_party_creature(&self, _: usize) -> Answer<u32> { Err(Left) }
        fn max_level(&self) -> Answer<i32> { Ok(50) }
        fn difficulty_level(&self) -> Answer<u32> { Ok(1) }
        fn combat_debug_log(&self) -> bool { false }
        fn skill_achievement_unlocked(&self) -> bool { false }
        fn rand_seed(&self) -> Answer<u32> { Ok(1) }
        fn set_rand_seed(&mut self, _: u32) {}
    }

    impl TalentFacts for MockTalentWorld {
        fn talent_flags(&self, _: u32) -> u16 { 8 }
        fn in_area(&self, _: u32) -> Answer<bool> { Ok(true) }
        fn spell_category(&self, spell: i32) -> i32 { self.spell_cats.get(&spell).copied().unwrap_or(0) }
        fn spell_rank(&self, spell: i32) -> i32 { self.spell_ranks.get(&spell).copied().unwrap_or(0) }
        fn feat_category(&self, _: u16) -> i32 { 0 }
        fn feat_rank(&self, _: u16) -> i32 { 0 }
        fn talent_included(&self, _: u32, _: i32, id: i32, _: i32) -> Answer<bool> { Ok(!self.excluded_spells.contains(&id)) }
        fn lists_readable(&self, _: u32) -> Answer<()> { Ok(()) }
        fn equipped_casts(&self, _: u32) -> Answer<Vec<CastProperty>> { Ok(self.equipped_casts.clone()) }
        fn repository_casts(&self, _: u32) -> Answer<Vec<CastProperty>> { Ok(self.repo_casts.clone()) }
        fn spell_restricted_by_armor(&self, _: u32, spell: i32) -> Answer<bool> { Ok(self.armor_blocked.contains(&spell)) }
    }

    #[test]
    fn pure_class_jedi_has_talent_for_items_and_spell_like_abilities() {
        let mut w = MockTalentWorld::jedi();
        w.spell_cats.insert(186, 0x1104); // Medpac / Energy Shield cast-spell
        w.spell_cats.insert(200, 0x1104); // Spell-like ability
        w.repo_casts.push(CastProperty { spell: 186, item: 0x500, property: 0 });
        w.spell_likes.push(tsl_rules::SpellLike { spell: 200, ready: 1, uses: 5 });
        assert_eq!(has_talent(&w, 1, SPELL, 186), Ok(true));
        assert_eq!(has_talent(&w, 1, SPELL, 200), Ok(true));
    }

    #[test]
    fn best_talent_picks_highest_rank_honors_cr_max_exclusions_armor_and_alignment_zones() {
        let mut w = MockTalentWorld::jedi();
        // Force Storm (rank 18, known first), Shock (rank 3, known second), Excluded (rank 20),
        // Armor-restricted (rank 25), Over-CR (rank 30).
        w.known = vec![10, 11, 12, 13, 14];
        for (id, rank) in [(10, 18), (11, 3), (12, 20), (13, 25), (14, 30)] {
            w.spell_cats.insert(id, 0x1101);
            w.spell_ranks.insert(id, rank);
            w.spell_costs.insert(id, 20);
        }
        w.excluded_spells.insert(12);
        w.armor_blocked.insert(13);
        w.has_zones = true;
        w.alignment_zone = 0;

        // cr_max = 25 filters out id 14 (rank 30); id 13 is armor-blocked; id 12 is excluded;
        // id 10 (rank 18) MUST beat id 11 (rank 3) even though id 11 comes later!
        let req = Request::best(0x1101, 25, 0, TALENT_INVALID, TALENT_INVALID);
        let picked = pick_talent(&w, 1, &req, 42).unwrap();
        assert_eq!((picked.kind, picked.id), (SPELL, 10));

        // Force Body level 0 (50% FP / 50% HP on cost 20 -> 10 FP, 10 HP): affordable at 10 FP, 11 HP (leaves 1 HP).
        w.fp = 10;
        w.hp = 11;
        w.force_body_level = Some(0);
        assert_eq!(power_affordable(&w, 1, 1, 10), Ok(true));
        // At 10 HP (leaves 0 HP), NOT affordable.
        w.hp = 10;
        assert_eq!(power_affordable(&w, 1, 1, 10), Ok(false));
    }
}
