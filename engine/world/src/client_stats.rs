//! The functions are methods of chargen.rs' [`Stats`] (the CSWCLevelUpStats the chargen and the
//! level up edit is the same object); chargen.rs' own entry points call these with no server
//! creature, as the chargen's creature has none. The server creature is a [`Server`] the caller
//! fills from its world (tsl-sim's creature, a recording, or the runtime memory).

use crate::chargen::{
    Stats, Tables, class_can_use, class_grants, class_granted_level, class_pc_granted, is_jedi, modifier, recommended_skill, table_at,
};
use crate::rules_load::Class;

/// The server creature behind the stats' client creature
/// the fields the client stats read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server {
    pub tag: Vec<u8>,
    pub stats_6c: u32,
    pub flag_11ac: u32,
    /// : the row of the level multiplier table
    /// the level it multiplies (0: the G_PC_LEVEL global number, `pc_level`).
    pub multiplier_row: u8,
    pub level: i8,
    /// C2DA::GetFLOATEntry(row, "LevelMult") (where the cell is missing the game multiplies its
    /// stack's leftover: give that here).
    pub multiplier: f32,
    pub pc_level: i8,
    /// The item in inventory slot 2 (the body): None without one; Some(None) an item without a
    /// base item; Some(Some(b)) the base item's byte.
    pub armor: Option<Option<u8>>,
}

/// The derived block : the first twelve, which
/// refreshes ([0] the attacks, [1] and [2] the STR modifier, [8] 0, [9] 0, [10] 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Derived {
    pub bytes: [u8; 12],
}

impl Default for Derived {
    fn default() -> Derived {
        Derived::new()
    }
}

impl Derived {
    /// bytes 0-11: 0 x8, 1, 4, 0, 2.
    pub fn new() -> Derived {
        Derived { bytes: [0, 0, 0, 0, 0, 0, 0, 0, 1, 4, 0, 2] }
    }
}

/// CExoString::CompareNoCase's equality (the tags).
fn tag_is(tag: &[u8], name: &[u8]) -> bool {
    tag.eq_ignore_ascii_case(name)
}

/// : an int list holds `value`.
pub fn list_holds(list: &[i32], value: i32) -> bool {
    list.contains(&value)
}

/// : the class's SpellKnownTable at `level` (1-50) and spell level `spell_level`, below
/// the level's spell gain; 0 otherwise.
pub fn class_spell_level(c: &Class, level: u8, spell_level: u8) -> u8 {
    if level == 0 || level > 0x32 {
        return 0;
    }
    if spell_level >= c.spell_gain[level as usize - 1] {
        return 0;
    }
    match &c.spells_known_table {
        None => 0,
        Some(rows) => rows.get(level as usize - 1).and_then(|r| r.as_ref()).and_then(|r| r.get(spell_level as usize)).copied().unwrap_or(0),
    }
}

/// The power achievements checks: every power of a list known in slot 0 or 1 gives
/// the achievement ("achievement_%d" through the platform's interface).
pub const ACHIEVEMENT_POWERS: [(u32, &[i32]); 2] = [(0x27, &[0x11, 0x89, 0xb4, 0x24, 0x86, 0xaf, 0x2c, 0xd]), (0x26, &[0x9b, 0xb, 0x1f, 0xb1, 0xa1, 0x19, 0x26, 0x20])];

/// The party members' feat columns: HANDMAIDEN, BAODUR, HANHARR, HK47, G0T0
/// ATTON, in order of tags.
const PARTY_COLUMNS: [&[u8]; 6] = [b"handmaiden", b"baodur", b"hanharr", b"hk47", b"g0t0", b"atton"];

impl Stats {
    pub fn total_level(&self, server: Option<&Server>) -> u8 {
        let sum: i32 = (0..self.class_count).map(|i| self.class_level(i) as i32).sum();
        let Some(s) = server else { return sum as u8 };
        if s.stats_6c != 0 || s.flag_11ac != 0 || s.multiplier_row == 0 {
            return sum as u8;
        }
        let mut level = s.level;
        if level == 0 {
            level = s.pc_level;
        }
        let level = if (level as i32) < 1 { 1i8 } else { level };
        let product = level as f64 * s.multiplier as f64;
        let mut out = sum + product as i32 - 1;
        if out < 0 {
            out = 1;
        }
        out as u8
    }

    /// : the armour class, plus with `bonus` the WIS modifier when
    /// positive for a creature that knows power 0xb3 (any slot) and whose server creature wears no
    /// body item, or one whose base item's is 0.
    pub fn armor_class_with(&self, bonus: bool, server: Option<&Server>) -> i32 {
        let mut b: i16 = 0;
        if bonus
            && self.knows_power(0, 0xb3)
            && let Some(s) = server
        {
            let wis = modifier(self.abilities[4]);
            let counts = match s.armor {
                None => true,
                Some(None) => false,
                Some(Some(flag)) => flag == 0,
            };
            if counts && wis > 0 {
                b = b.wrapping_add(wis as i16);
            }
        }
        self.armor_class as i32 + b as i32
    }

    /// on slot `slot`: its list of `kind` holds `spell` (the count read as a WORD).
    /// Only kind 0 lists exist on the client.
    pub fn slot_knows(&self, slot: u8, kind: u8, spell: i32) -> bool {
        if kind != 0 {
            return false;
        }
        self.known.get(slot as usize).is_some_and(|k| k.iter().take(k.len() & 0xffff).any(|&s| s == spell))
    }

    /// : any slot below the class count knows it.
    pub fn knows_power(&self, kind: u8, spell: i32) -> bool {
        (0..self.class_count).any(|i| self.slot_knows(i, kind, spell))
    }

    /// : a slot below 2 adds a power CSWSpellArray::GetSpell has (0 <=
    /// spell < `spells`), once.
    pub fn add_known_power(&mut self, slot: u8, spell: i32, spells: i32) {
        if slot < 2 && spell >= 0 && spell < spells && !self.known[slot as usize].contains(&spell) {
            self.known[slot as usize].push(spell);
        }
    }

    pub fn remove_known_power(&mut self, slot: u8, spell: i32, spells: i32) {
        if slot < 2
            && spell >= 0
            && spell < spells
            && let Some(at) = self.known[slot as usize].iter().position(|&s| s == spell)
        {
            self.known[slot as usize].remove(at);
        }
    }

    /// on a slot: its kind 0 list emptied (from the end).
    fn clear_slot_powers(&mut self, slot: usize) {
        if let Some(k) = self.known.get_mut(slot) {
            k.clear();
        }
    }

    /// : every slot below the class count emptied.
    pub fn reset_known_powers(&mut self) {
        for i in 0..self.class_count {
            self.clear_slot_powers(i as usize);
        }
    }

    pub fn reset_slot_powers(&mut self, slot: u8) {
        if slot < 2 {
            self.clear_slot_powers(slot as usize);
        }
    }

    /// GetKnownSpell(slot, kind, index): the kind 0 list's entry, else -1.
    pub fn known_spell(&self, slot: u8, kind: u8, index: u8) -> i32 {
        if slot >= 2 || kind != 0 {
            return -1;
        }
        self.known[slot as usize].get(index as usize).copied().unwrap_or(-1)
    }

    pub fn spells_per_day_left(&self, slot: u8, kind: u8) -> u8 {
        if slot >= 2 || kind != 0 { 0 } else { self.spells_per_day[slot as usize] }
    }

    pub fn skill_rank_total(&self, t: &Tables, skill: u16) -> u8 {
        if (skill as usize) < t.skill_count() { self.skill_totals.get(skill as usize).copied().unwrap_or(0) } else { 0 }
    }

    pub fn max_hit_points(&self) -> i16 {
        self.max_hit_points
    }

    /// SetClassLevel: a slot below 2.
    pub fn set_class_level(&mut self, slot: u8, level: u8) {
        if let Some(c) = self.classes.get_mut(slot as usize) {
            c.level = level;
        }
    }

    /// : the class, then the reflex, will and fortitude saves and the
    /// derived block.
    pub fn set_slot_class(&mut self, t: &Tables, slot: u8, class: u8) {
        if slot < 2 {
            self.classes[slot as usize].class = class;
            self.set_reflex(t);
            self.set_will(t);
            self.set_fort(t);
            self.update_derived(t);
        }
    }

    pub fn set_slot_level(&mut self, t: &Tables, slot: u8, level: u8) {
        if slot < 2 {
            self.classes[slot as usize].level = level;
            self.set_reflex(t);
            self.set_will(t);
            self.set_fort(t);
            self.update_derived(t);
        }
    }

    pub fn has_listed_feat(&self, feat: u16) -> bool {
        self.feats.contains(&feat)
    }
    /// : the feat at `index` of the first list, 0xffff past it.
    pub fn feat_at(&self, index: u16) -> u16 {
        self.feats.get(index as usize).copied().unwrap_or(0xffff)
    }

    /// : the feat's record (the first whose feat matches) takes `uses`, or
    /// a new record goes at the end.
    pub fn set_feat_uses(&mut self, feat: u16, uses: u8) {
        match self.feat_uses.iter_mut().find(|r| r.0 == feat) {
            Some(r) => r.1 = uses,
            None => self.feat_uses.push((feat, uses)),
        }
    }

    /// : both feat lists and the uses emptied.
    pub fn clear_feat_lists(&mut self) {
        self.feats.clear();
        self.bonus_feats.clear();
        self.feat_uses.clear();
    }

    pub fn tag(&self) -> &[u8] {
        &self.tag
    }

    pub fn replace_derived(&mut self, block: Option<Derived>) {
        if self.derived_set == 0 {
            self.derived_set = 1;
        }
        self.derived = block;
    }

    pub fn update_derived(&mut self, t: &Tables) {
        let attacks = self.derived_attacks(t);
        let str_mod = modifier(self.abilities[0]) as i32;
        if let Some(d) = self.derived.as_mut() {
            d.bytes[0] = attacks as u8;
            d.bytes[1] = str_mod as u8;
            d.bytes[2] = str_mod as u8;
            d.bytes[8] = 0;
            d.bytes[9] = 0;
            d.bytes[10] = 1;
        }
    }

    /// : (the attack bonus tables' sum + 4) / 5, at least 1.
    pub fn derived_attacks(&self, t: &Tables) -> i32 {
        let mut sum = 0i32;
        for i in 0..self.class_count {
            if let Some(c) = t.class(self.class(i)) {
                sum += table_at(&c.attack, self.class_level(i)) as u8 as i32;
            }
        }
        let n = (sum + 4) / 5;
        if n == 0 { 1 } else { n }
    }

    /// GetCanUseSkill: Stealth (2) with power 0x9c, 0x9d or 0x9e known or feat 0xc9
    /// a trained-only skill with a rank; an untrained one any class of the creature can use.
    pub fn can_use_skill_whole(&self, t: &Tables, skill: u16) -> bool {
        if skill as usize >= t.skill_count() {
            return false;
        }
        if skill == 2 && (self.knows_power(0, 0x9c) || self.knows_power(0, 0x9d) || self.knows_power(0, 0x9e) || self.has_feat(0xc9)) {
            return true;
        }
        let untrained = t.skills.get(skill as usize).is_some_and(|s| s.flags & 2 != 0);
        if !untrained {
            return self.rank(skill) as i8 >= 1;
        }
        (0..self.class_count).any(|i| t.class(self.class(i)).is_some_and(|c| class_can_use(t, c, skill)))
    }

    /// : the last class's granted level reached (
    /// level); a minimum spell level some spell-casting class's SpellKnownTable reaches at its
    /// level; MinCharLevel; the base attack bonus; the base STR, DEX, INT and WIS; the
    /// prerequisites; REQSKILL usable.
    pub fn meets_requirements_whole(&self, t: &Tables, feat: u16, pending: &[u16], server: Option<&Server>) -> bool {
        let Some(f) = t.feat(feat) else { return false };
        if let (_, Some(c)) = self.last_class(t) {
            let granted = class_granted_level(c, feat);
            if granted != 0xff && self.total_level(server) < granted {
                return false;
            }
        }
        if f.min_spell_level != 0 {
            let mut found = false;
            let mut i = 0u8;
            while !found && i < self.class_count {
                let class = self.class(i);
                if let Some(c) = t.class(class)
                    && c.spell_caster != 0
                    && class_spell_level(c, self.class_level(i), f.min_spell_level) != 0
                {
                    found = true;
                }
                i = i.wrapping_add(1);
            }
            if !found {
                return false;
            }
        }
        if self.total_level(server) < f.min_level.unwrap_or(0) {
            return false;
        }
        if (self.base_attack(t) as i32) < f.min_attack as i32 {
            return false;
        }
        let [str_, dex, int, wis] = f.min_abilities;
        if self.base[0] < str_ || self.base[1] < dex || self.base[3] < int || self.base[4] < wis {
            return false;
        }
        if !self.prerequisites_met(f, pending) {
            return false;
        }
        f.req_skill == 0xffff || self.can_use_skill_whole(t, f.req_skill)
    }

    /// The test and share: Bao-Dur's and Kreia's -1 column stops a feat
    /// for them.
    fn party_column_forbids(&self, f: &crate::rules_load::Feat) -> bool {
        (tag_is(&self.tag, b"baodur") && f.npcs[1] == 0xff) || (tag_is(&self.tag, b"kreia") && f.npcs[6] == 0xff)
    }

    /// whole: chargen.rs' `feat_eligible` with the tag's columns and the server
    /// creature's level.
    pub fn feat_eligible_whole(&self, t: &Tables, feat: u16, regular: u8, bonus: u8, pending: &[u16], server: Option<&Server>) -> bool {
        if feat == 0xcf || feat == 0xee {
            return false;
        }
        let Some(f) = t.feat(feat) else { return false };
        if regular == 0 && bonus == 0 {
            return false;
        }
        if self.party_column_forbids(f) {
            return false;
        }
        if self.feats.contains(&feat) || pending.contains(&feat) {
            return false;
        }
        if !self.meets_requirements_whole(t, feat, pending, server) {
            return false;
        }
        let (r, b) = self.feat_lists(t, feat);
        if !r && !b {
            return false;
        }
        let (mut reg, mut bon) = (regular, bonus);
        let mut taken = vec![false; pending.len()];
        for (i, &p) in pending.iter().enumerate() {
            let (pr, pb) = self.feat_lists(t, p);
            if pr && !pb {
                if reg == 0 {
                    return false;
                }
                taken[i] = true;
                reg -= 1;
            }
            if !pr && pb && bon != 0 {
                taken[i] = true;
                bon -= 1;
            }
        }
        let mut placed = false;
        if r && !b {
            if reg == 0 {
                return false;
            }
            reg -= 1;
            placed = true;
        }
        if !r && b {
            if bon == 0 {
                return false;
            }
            bon -= 1;
            placed = true;
        }
        for &done in &taken {
            if !done {
                if reg == 0 {
                    if bon == 0 {
                        return false;
                    }
                    bon -= 1;
                } else {
                    reg -= 1;
                }
            }
        }
        if !placed && reg == 0 && bon == 0 {
            return false;
        }
        true
    }

    /// whole: the race's feats at level 1 without
    /// experience; the last class's granted ones at its level (a Jedi's 0xd4-0xdb at the Jedi
    /// level; Bao-Dur's and Kreia's -1 columns stop theirs); those not granted: with `pc` the
    /// _PC_Granted ones, else the party member's own column (by the tag: HANDMAIDEN, BAODUR
    /// HANHARR, HK47, G0T0, ATTON) at the class levels' sum; then with `pc` feat 0xce. Each is
    /// added to the feats (AddUnique); returned in order as the game's list gets them (0xcf and
    /// 0xee granted by the class are added but not listed).
    pub fn grant_level_feats_whole(&mut self, t: &Tables, pc: bool, server: Option<&Server>) -> Vec<u16> {
        let sum: u32 = (0..self.class_count).map(|i| self.class_level(i) as u32).sum();
        let jedi_level: u32 = (0..self.class_count).filter(|&i| is_jedi(self.class(i))).map(|i| self.class_level(i) as u32).sum();
        let race_feats: Vec<u16> = t.race(self.race).and_then(|r| r.feats.clone()).unwrap_or_default();
        let mut out = Vec::new();
        fn add(s: &mut Stats, out: &mut Vec<u16>, f: u16, list: bool) {
            if !s.feats.contains(&f) {
                s.feats.push(f);
            }
            if list {
                out.push(f);
            }
        }
        for id in 0..t.feat_count() {
            let Some(feat) = t.feat(id) else { continue };
            if self.total_level(server) == 1 && self.experience == 0 && race_feats.contains(&id) {
                add(self, &mut out, id, true);
                continue;
            }
            let (last, class) = self.last_class(t);
            let Some(c) = class else { continue };
            let last_level = self.class_level(self.class_count.wrapping_sub(1));
            match class_grants(c, id) {
                None => {
                    if class_pc_granted(c, id) && pc {
                        add(self, &mut out, id, true);
                    } else if let Some(col) = PARTY_COLUMNS.iter().position(|n| tag_is(&self.tag, n)) {
                        let v = feat.npcs[col];
                        if v != 0 && v as u32 == sum {
                            add(self, &mut out, id, true);
                        }
                    }
                }
                Some(granted) if !(0xd4..=0xdb).contains(&id) => {
                    if granted == last_level && !self.party_column_forbids(feat) {
                        add(self, &mut out, id, id != 0xcf && id != 0xee);
                    }
                }
                Some(granted) => {
                    if is_jedi(last) && granted as u32 == jedi_level {
                        add(self, &mut out, id, true);
                    }
                }
            }
        }
        if pc && !self.has_feat(0xce) {
            add(self, &mut out, 0xce, true);
        }
        out
    }

    /// whole: Stealth (2) counts for G0T0 (the server creature's tag)
    /// whatever DroidCanUse says. Without a server creature the game reads a null one's tag (the
    /// chargen never asks for Stealth that way); taken as not G0T0 here.
    pub fn recommended_skills_whole(&mut self, t: &Tables, class: u8, all: bool, server: Option<&Server>) {
        let Some(c) = t.class(class) else { return };
        let count = t.skill_count() as i32;
        let mut n = 1;
        while self.skill_points != 0 && n <= count {
            if let Some(skill) = recommended_skill(c, n) {
                let mut ok = true;
                if !all {
                    let flags = t.skills.get(skill as usize).map_or(0, |s| s.flags);
                    let g0t0 = skill == 2 && server.is_some_and(|s| tag_is(&s.tag, b"g0t0"));
                    if flags & 0x10 == 0 || (self.race == 5 && flags & 0x20 == 0 && !g0t0) {
                        ok = false;
                    }
                }
                if ok {
                    while self.raise_skill_with(t, skill, server) {}
                }
            }
            n += 1;
        }
    }

    /// : the level up's reset: no skill points, the skills and their totals
    /// cleared, the feat lists and uses emptied, every slot's powers reset, this level's feats
    /// granted again (not listed, not as the player), the inventory list emptied.
    pub fn reset_level_up(&mut self, t: &Tables, server: Option<&Server>) {
        self.skill_points = 0;
        self.clear_skills();
        self.update_skill_totals(t);
        self.clear_feat_lists();
        self.reset_known_powers();
        self.grant_level_feats_whole(t, false, server);
        self.inventory.clear();
    }

    pub fn race_string(&self, t: &Tables, tlk: &dyn Fn(i32) -> Vec<u8>) -> Vec<u8> {
        if !self.subrace.is_empty() {
            return self.subrace.clone();
        }
        // The race row past the table: the game reads past the array; nothing here.
        t.race(self.race).map(|r| tlk(r.name)).unwrap_or_default()
    }

    /// GetClassesString(separator): for each class, the text so far, the separator
    /// (none before the first; a NUL separator adds nothing), the class's name, " (", the slot's
    /// level and ")".
    pub fn classes_string(&self, t: &Tables, separator: u8, tlk: &dyn Fn(i32) -> Vec<u8>) -> Vec<u8> {
        let mut out = Vec::new();
        let mut sep: u8 = 0;
        for i in 0..self.class_count {
            let Some(c) = t.class(self.class(i)) else { continue };
            if sep != 0 {
                out.push(sep);
            }
            out.extend(tlk(c.name));
            out.extend_from_slice(b" (");
            out.extend(self.class_level(i).to_string().into_bytes());
            out.push(b')');
            sep = separator;
        }
        out
    }

    /// GetPortrait(variant): without portraits.2da or `variant`, the portrait's resref
    /// else by GoodEvil below 11, 21 and 31 BaseResRefVVVE, VVE, VE
    /// 31-40 BaseResRefE, above 40 the resref; the cell of the portrait id's row (a CResRef of it:
    /// lowercased, 16 bytes) when found, the resref when not.
    pub fn portrait_for_alignment(&self, t: &Tables, variant: bool) -> Vec<u8> {
        let own = || {
            let end = self.portrait.iter().position(|&b| b == 0).unwrap_or(16);
            self.portrait[..end].to_vec()
        };
        let Some(p) = t.portraits.as_ref() else { return own() };
        if !variant {
            return own();
        }
        let ge = self.good_evil as i16;
        let column: &[u8] = if ge < 0xb {
            b"BaseResRefVVVE"
        } else if ge < 0x15 {
            b"BaseResRefVVE"
        } else if ge < 0x1f {
            b"BaseResRefVE"
        } else if ge > 0x28 {
            return own();
        } else {
            b"BaseResRefE"
        };
        let (text, found) = p.string_entry(self.portrait_id as i32, column);
        if !found {
            return own();
        }
        let r = crate::rules_load::resref_bytes(&text);
        r[..crate::rules_load::resref_len(&r)].to_vec()
    }

    /// : the achievements whose powers are all known in slot 0 or slot 1.
    pub fn power_achievements(&self) -> Vec<u32> {
        let mut out = Vec::new();
        for (id, powers) in ACHIEVEMENT_POWERS {
            if powers.iter().all(|p| list_holds(&self.known[0], *p) || list_holds(&self.known[1], *p)) {
                out.push(id);
            }
        }
        out
    }
}

// --- the constructors, the known-spell count, the portraits and the secondary range (package
// cli-gui-saveload-sheet-stats) ---------------------------------------------------------------

/// CSWCCreatureStats' dispatch table (the constructor's first store) and CSWCLevelUpStats'.
pub const VTABLE: u32 = 0x009a_3948;
pub const LEVEL_UP_VTABLE: u32 = 0x009a_3950;

pub const CONSTRUCTED: [(u32, &[u8]); 8] = [
    (0x41, &[0; 6]),
    (0x4a, &[0; 2]),
    (0x52, &[0]),
    (0x54, &[0x00, 0x00, 0xc0, 0x40]),
    (0x60, &[0; 4]),
    (0x64, &[0]),
    (0xdc + 0x19, &[0, 0xff, 0xff]),
    (0xfc + 0x19, &[0, 0xff, 0xff]),
];

pub fn class_slot_bytes() -> [u8; 0x1e] {
    let mut b = [0u8; 0x1e];
    b[0x1a] = 0xff;
    b[0x1b] = 0xff;
    b
}

impl Stats {
    pub fn number_known_spells(&self, slot: u8, kind: u8) -> u16 {
        if slot >= 2 {
            return 0;
        }
        match kind {
            0 => self.known[slot as usize].len() as u16,
            _ => 0,
        }
    }

    pub fn set_portrait_id_with(&mut self, p: &mut impl Portraits, id: u16) {
        p.reset();
        if p.set_portrait_id(id) {
            let r = p.get_portrait(0);
            self.portrait = r.map(|b| b.to_ascii_lowercase());
        }
        self.portrait_id = id;
    }
}

pub trait Portraits {
    /// CSWPortrait::CSWPortrait (a fresh local, its resref empty).
    fn reset(&mut self);
    /// CResRef::operator= into the local's resref (+0): `resref` copied (lowercased by the operator).
    fn set_resref(&mut self, resref: [u8; 16]);
    /// CSWPortrait::SetPortraitId(id): nonzero when it found the row.
    fn set_portrait_id(&mut self, id: u16) -> bool;
    /// CSWPortrait::GetPortrait(&out, variant): the resref it gives.
    fn get_portrait(&mut self, variant: u32) -> [u8; 16];
    /// CExoResMan::Exists(&resref, type, 0).
    fn exists(&mut self, resref: [u8; 16], kind: u32) -> bool;
}

pub const CUSTOM_MALE: &[u8] = b"po_hu_m_99_";
pub const CUSTOM_FEMALE: &[u8] = b"po_hu_f_99_";

/// CSWCCreatureStats::CheckCustomPortrait(&resref, female): a local CSWPortrait given the resref
/// (operator=), its GetPortrait(3) asked of the resource manager as a TGA (type 3); found, 1 and the resref is left
/// missing, the resref becomes "po_hu_f_99_" (female nonzero) or "po_hu_m_99_" and 0.
pub fn check_custom_portrait(p: &mut impl Portraits, resref: &mut [u8; 16], female: u32) -> u32 {
    p.reset();
    p.set_resref(resref.map(|b| b.to_ascii_lowercase()));
    let name = p.get_portrait(3);
    if p.exists(name, 3) {
        return 1;
    }
    let fallback = if female != 0 { CUSTOM_FEMALE } else { CUSTOM_MALE };
    // CResRef::operator=(const char *): the text copied into the 16 bytes, NUL padded.
    let mut r = [0u8; 16];
    r[..fallback.len()].copy_from_slice(fallback);
    *resref = r;
    0
}

pub fn secondary_range(letter: &[u8], floats: [u32; 5]) -> Option<u32> {
    match letter {
        b"T" | b"P" => Some(floats[0]),
        b"S" => Some(floats[1]),
        b"M" => Some(floats[2]),
        b"L" => Some(floats[3]),
        b"W" => Some(floats[4]),
        _ => None,
    }
}

pub fn alignment_token(tlk: &dyn Fn(i32) -> Vec<u8>) -> Vec<u8> {
    tlk(0)
}

#[cfg(test)]
#[path = "client_stats_tests.rs"]
mod tests;
