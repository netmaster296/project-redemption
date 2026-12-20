//! The server's side (what the message does) is tsl-rules' `levelup`.

use super::*;

pub const STEPS: usize = 5;
pub const STEP_ABILITIES: usize = 0;
pub const STEP_SKILLS: usize = 1;
pub const STEP_FEATS: usize = 2;
pub const STEP_POWERS: usize = 3;
pub const STEP_FINISH: usize = 4;

/// The client stats of a server creature, as the client's CSWCCreatureStats mirrors it and
/// copies it into the level up's new creature: the experience, the starting
/// package and gender, the alignment (GoodEvil clamped to 0-100, the CNPC one to -1..100)
/// the base abilities through their setters (STR, DEX keeping the armour class, CON, INT
/// WIS, CHA), the hit points (current and maximum the server's), the Force points, the class
/// slots with their levels and known powers, the race and subrace, the saves, the feats, the
/// skill ranks (and their totals), the tag and the portrait. The skill points stay the
/// constructor's 0.
pub fn stats_of(t: &Tables, c: &crate::Creature, max_hp: i16, max_fp: i16, defense: i16) -> Stats {
    let mut s = Stats::new(t);
    let st = &c.stats;
    s.experience = st.experience;
    s.starting_package = st.starting_package;
    s.gender = st.gender;
    s.good_evil = (st.good_evil as i16).clamp(0, 100) as u16;
    s.base_cnpc_alignment = (st.base_alignment as i16).clamp(-1, 100) as u16;
    s.race = st.race;
    s.subrace = st.subrace.clone();
    s.subrace_index = st.subrace_index;
    s.tag = c.object.tag.clone();
    s.portrait = c.object.portrait;
    s.portrait_id = c.object.portrait_id;
    // The class slots first (the setters read the classes), then the abilities.
    s.class_count = st.rules.class_count.min(2);
    for i in 0..s.class_count as usize {
        s.classes[i] = ClassSlot { class: st.rules.classes[i].class, level: st.rules.classes[i].level };
        s.known[i] = st.rules.classes[i].known[0].clone();
    }
    // tsl-world's abilities are STR, DEX, INT, WIS, CON, CHA.
    let a = st.abilities;
    s.set_str(t, a[0]);
    s.set_dex(t, a[1], true);
    s.set_con(t, a[4]);
    s.set_int(t, a[2]);
    s.set_wis(t, a[3]);
    s.set_cha(t, a[5]);
    s.hit_points = c.object.max_hp as i16;
    s.current_hit_points = c.object.current_hp as i16;
    s.max_hit_points = max_hp;
    s.force_points = st.rules.current_force_points;
    s.max_force_points = max_fp;
    // the armour class the server told the client (GetArmorClass).
    s.armor_class = defense;
    s.set_fort(t);
    s.set_will(t);
    s.set_reflex(t);
    s.feats = st.rules.feats.clone();
    s.bonus_feats = st.rules.bonus_feats.clone();
    for (i, r) in s.skill_ranks.iter_mut().enumerate() {
        *r = st.rules.skill_ranks.get(i).copied().unwrap_or(0) as u8;
    }
    s.update_skill_totals(t);
    s.ability_points = 0;
    s.skill_points = 0;
    s
}

/// : the powers the last class gives at its level (a Jedi class's
/// 0 for none).
pub fn powers_to_pick(t: &Tables, s: &Stats) -> u8 {
    let (class, def) = s.last_class(t);
    let Some(def) = def else { return 0 };
    if !is_jedi(class) {
        return 0;
    }
    let level = s.class_level(s.class_count.wrapping_sub(1));
    if level == 0 || level > 50 {
        return 0;
    }
    let i = level as usize - 1;
    if def.spell_gain[i] > 0 && def.spells_known[i] != 0xff { def.spells_known[i] } else { 0 }
}

/// automatic forms and powers (the same switch as the server's: the base Jedi
/// classes by the Jedi level, the prestige classes by the last slot's level), each added to
/// the last slot's known powers and returned.
pub fn automatic_powers(s: &mut Stats) -> Vec<i32> {
    let last = s.class_count.wrapping_sub(1);
    let class_level = s.class_level(last);
    let jedi: u32 = (0..s.class_count).filter(|&i| is_jedi(s.class(i))).map(|i| s.class_level(i) as u32).sum();
    let mut out = Vec::new();
    for i in 0..s.class_count {
        let p = match s.class(i) {
            3 => match jedi {
                11 => 0x102,
                12 => 0x103,
                13 => 0x104,
                14 => 0x109,
                _ => -1,
            },
            4 => match jedi {
                11 => 0x102,
                12 => 0x109,
                13 => 0x103,
                14 => 0x104,
                _ => -1,
            },
            5 => match jedi {
                11 => 0x102,
                12 => 0x104,
                13 => 0x109,
                14 => 0x103,
                _ => -1,
            },
            0xc => match class_level {
                1 => 0xa7,
                5 => 0xa8,
                9 => 0xa9,
                13 => 0xaa,
                17 => 0xab,
                _ => -1,
            },
            0xd | 0x10 => match class_level {
                1 => 0x9c,
                7 => 0x9d,
                13 => 0x9e,
                _ => -1,
            },
            0xe => match class_level {
                1 => 0xa4,
                5 => 0xa5,
                9 => 0xa6,
                _ => -1,
            },
            0xf => match class_level {
                1 => 0x90,
                5 => 0x91,
                9 => 0x92,
                13 => 0x93,
                17 => 0x94,
                _ => -1,
            },
            _ => -1,
        };
        if p != -1 {
            s.add_known(last, p);
            out.push(p);
        }
    }
    out
}

impl Stats {
    /// : a known power added to a slot (once).
    pub fn add_known(&mut self, slot: u8, spell: i32) {
        if let Some(k) = self.known.get_mut(slot as usize)
            && !k.contains(&spell)
        {
            k.push(spell);
        }
    }

    /// : known in any slot.
    pub fn knows(&self, spell: i32) -> bool {
        (0..self.class_count as usize).any(|i| self.known.get(i).is_some_and(|k| k.contains(&spell)))
    }
}

pub struct Powers<'a> {
    pub spells: &'a [rules_load::Spell],
}

impl Powers<'_> {
    fn spell(&self, id: i32) -> Option<&rules_load::Spell> {
        usize::try_from(id).ok().and_then(|i| self.spells.get(i))
    }

    /// : the spell's level for a class (0xff for the classes without one).
    fn level_for(sp: &rules_load::Spell, class: u8) -> u8 {
        let i = match class {
            0..=2 | 9 | 10 => return 0xff,
            3 => 0,
            4 => 1,
            5 => 2,
            0xb => 4,
            0xc => 5,
            0xd => 6,
            0xe => 7,
            0xf => 8,
            0x10 => 9,
            _ => 3,
        };
        sp.class_levels[i]
    }

    /// : every master spell (then prerequisites
    /// each list ended by -1) known or picked, and the spell's level for the last class no more
    /// than the level.
    pub fn prerequisites_met(&self, t: &Tables, s: &Stats, sp: &rules_load::Spell, pending: &[i32]) -> bool {
        self.prerequisites_met_with(t, s, sp, pending, None)
    }

    pub fn prerequisites_met_with(&self, t: &Tables, s: &Stats, sp: &rules_load::Spell, pending: &[i32], server: Option<&crate::client_stats::Server>) -> bool {
        for list in [&sp.master_spell_ids, &sp.prerequisite_ids] {
            for &id in list.iter().take_while(|&&id| id != -1) {
                if !s.knows(id) && !pending.contains(&id) {
                    return false;
                }
            }
        }
        let (class, _) = s.last_class(t);
        Powers::level_for(sp, class) <= s.total_level(server)
    }

    /// : a spell of UserType 1 or 5 the last class has a
    /// level for, with picks (`picks` greater than the picked count), not known nor picked, its
    /// prerequisites met.
    pub fn eligible(&self, t: &Tables, s: &Stats, spell: i32, picks: u8, pending: &[i32]) -> bool {
        self.eligible_with(t, s, spell, picks, pending, None)
    }

    pub fn eligible_with(&self, t: &Tables, s: &Stats, spell: i32, picks: u8, pending: &[i32], server: Option<&crate::client_stats::Server>) -> bool {
        let Some(sp) = self.spell(spell) else { return false };
        if sp.user_type != 1 && sp.user_type != 5 {
            return false;
        }
        let (class, _) = s.last_class(t);
        if Powers::level_for(sp, class) == 0xff || picks == 0 || s.knows(spell) || pending.contains(&spell) {
            return false;
        }
        if !self.prerequisites_met_with(t, s, sp, pending, server) {
            return false;
        }
        picks as usize > pending.len()
    }

    /// : the spells that can be picked, in order of their names (`name` the name's
    /// text; CExoString::operator>), leaving out those `exclude` holds (the screen's other
    /// lists), those whose is -2 and those without a name.
    pub fn available(&self, t: &Tables, s: &Stats, picks: u8, pending: &[i32], exclude: &[i32], name: &dyn Fn(i32) -> Vec<u8>) -> Vec<i32> {
        let mut out: Vec<i32> = Vec::new();
        for id in 0..self.spells.len() as i32 {
            if exclude.contains(&id) || pending.contains(&id) || !self.eligible(t, s, id, picks, pending) {
                continue;
            }
            let sp = &self.spells[id as usize];
            if sp.master_spell_ids[0] == -2 || sp.name == 0 {
                continue;
            }
            let n = name(id);
            let at = out.iter().position(|&o| name(o) > n);
            match at {
                Some(i) => out.insert(i, id),
                None => out.push(id),
            }
        }
        out
    }

    /// : the class's recommended powers by alignment (Dark_Recom at GoodEvil 40 or
    /// below, else Light_Recom; order), as many as the level gives, each eligible.
    pub fn recommended(&self, t: &Tables, s: &Stats) -> Vec<i32> {
        self.recommended_with(t, s, None)
    }

    pub fn recommended_with(&self, t: &Tables, s: &Stats, server: Option<&crate::client_stats::Server>) -> Vec<i32> {
        let picks = powers_to_pick(t, s);
        let mut out = Vec::new();
        let (_, Some(c)) = s.last_class(t) else { return out };
        if c.spell_caster == 0 {
            return out;
        }
        let light = s.good_evil as i16 > 40;
        let total = self.spells.len() as i32;
        let mut n = 1;
        while (out.len() as i32) < picks as i32 && n <= total {
            let spell = recommended_power(c, light, n) as i32;
            if self.eligible_with(t, s, spell, picks, &out, server) {
                out.push(spell);
            }
            n += 1;
        }
        out
    }
}

/// over the class's power records (UserType 1 or 5): the one whose
/// Light_Recom (or Dark_Recom) is `n`, failing one the (n+1)th recommended 0; 0xffff none.
pub fn recommended_power(c: &Class, light: bool, n: i32) -> u16 {
    let mut zeros = 0;
    let mut last = 0xffff_u16;
    for r in &c.spells {
        if r.user_type != 1 && r.user_type != 5 {
            continue;
        }
        let rec = if light { r.light } else { r.dark };
        if rec == n {
            return r.spell;
        }
        if rec == 0 && zeros != n {
            zeros += 1;
            last = r.spell;
        }
    }
    last
}

/// The attribute screen in its level-up mode: the entry values the server's base
/// scores, a point on every 4th
/// level, each raise and each lowering one point, never below the entry value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelPointBuy {
    pub values: [i32; 6],
    pub entry: [i32; 6],
    pub points: i32,
}

impl LevelPointBuy {
    /// The constructor's level-up branch: the values from the stats' base scores (the server
    /// creature's, which the copy holds), one point when the level is a multiple of 4.
    pub fn new(s: &Stats) -> LevelPointBuy {
        let values = POINT_BUY_ORDER.map(|i| s.base[i] as i32);
        LevelPointBuy { values, entry: values, points: if s.level().is_multiple_of(4) { 1 } else { 0 } }
    }

    /// : one more for a point (no cap at 18 in the level up).
    pub fn raise(&mut self, i: usize) {
        // (the game tests points > 0, then points - cost >= 0 with the cost 1)
        if self.points > 0 {
            self.points -= 1;
            self.values[i] += 1;
        }
    }

    /// : one less, the point back, unless at the entry value.
    pub fn lower(&mut self, i: usize) {
        if self.values[i] != self.entry[i] && self.values[i] > 8 {
            self.points += 1;
            self.values[i] -= 1;
        }
    }

    /// level-up branch: the class's PrimaryAbil up one, no points left.
    pub fn recommended(&mut self, t: &Tables, s: &Stats) {
        if let (_, Some(c)) = s.last_class(t) {
            let at = match c.primary_ability {
                0 => Some(0),
                1 => Some(1),
                2 => Some(2),
                3 => Some(4),
                4 => Some(3),
                5 => Some(5),
                _ => None,
            };
            if let Some(i) = at {
                self.values[i] += 1;
            }
        }
        self.points = 0;
    }

    pub fn apply(&self, t: &Tables, s: &mut Stats) {
        let v = self.values.map(|v| v as u8);
        s.set_str(t, v[0]);
        s.set_cha(t, v[5]);
        s.set_int(t, v[4]);
        s.set_wis(t, v[3]);
        s.set_con(t, v[2]);
        s.set_dex(t, v[1], true);
        s.ability_points = self.points as u8;
    }
}

/// A level up under way: the copy (old) and the stats the screens edit (new), the steps.
#[derive(Clone, Debug)]
pub struct LevelUp {
    pub old: Stats,
    pub new: Stats,
    pub steps: [bool; STEPS],
    pub step: i32,
    pub first: i32,
    /// The feats the level grants when it has no feats step (the ctor's : the
    /// popup 0xa512), and its automatic powers when it has no powers step (the
    /// popup 0x1b413).
    pub feats_popup: Vec<u16>,
    pub powers_popup: Vec<i32>,
    /// The server creature's cached CON, WIS and CHA modifiers:
    /// AbilitiesChanged's change of modifier is against them.
    pub server_mods: [i8; 3],
}

/// What CSWGuiLevelUpCharGen::AbilitiesChanged shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub vitality: i16,
    pub defense: i16,
    pub fort: i8,
    pub reflex: i8,
    pub will: i8,
    pub force: Option<i16>,
}

impl LevelUp {
    /// CSWGuiLevelUpCharGen's constructor (the copy, the edited stats' last class
    /// up a level) and CSWGuiLevelUpPanel's (the steps: abilities on a level that
    /// is a multiple of 4; skills when AddSkillPointsPerLevel gives points, the skill points
    /// first set to 0; feats when featgain gives picks, else the granted feats added now
    /// powers when the level gives some, else the automatic ones added now; the finish), then
    /// virtual method's first step.
    pub fn begin(t: &Tables, c: &crate::Creature, max_hp: i16, max_fp: i16, defense: i16) -> LevelUp {
        let old = stats_of(t, c, max_hp, max_fp, defense);
        let m = c.stats.rules.ability_modifiers;
        let server_mods = [m[2], m[4], m[5]];
        let mut new = old.clone();
        let last = new.class_count.wrapping_sub(1) as usize;
        if let Some(slot) = new.classes.get_mut(last) {
            slot.level = slot.level.wrapping_add(1);
        }
        let mut steps = [false; STEPS];
        steps[STEP_ABILITIES] = new.level().is_multiple_of(4);
        new.skill_points = 0;
        new.add_skill_points_per_level(t);
        steps[STEP_SKILLS] = new.skill_points != 0;
        let (reg, bon) = new.feat_gains(t);
        steps[STEP_FEATS] = reg as u32 + bon as u32 != 0;
        let mut feats_popup = Vec::new();
        if !steps[STEP_FEATS] {
            feats_popup = new.grant_level_feats(t, false);
        }
        steps[STEP_POWERS] = powers_to_pick(t, &new) != 0;
        let mut powers_popup = Vec::new();
        if !steps[STEP_POWERS] {
            powers_popup = automatic_powers(&mut new);
        }
        steps[STEP_FINISH] = true;
        let mut l = LevelUp { old, new, steps, step: -1, first: -1, feats_popup, powers_popup, server_mods };
        l.forward(t);
        l.first = l.step;
        l
    }

    /// The level the screens show (the edited stats').
    pub fn level(&self) -> u8 {
        self.new.level()
    }

    /// CSWGuiLevelUpCharGen::AbilitiesChanged: the level's hit points (the last
    /// class's HitDie plus the CON modifier, plus the level times the modifier's change from
    /// the server's, at least 1) on top of the copy's base, current and maximum; for a Jedi
    /// class the Force points the same way (ForceDie, WIS); the defense
    /// the saves.
    pub fn abilities_changed(&mut self, t: &Tables) -> Shown {
        let (class, def) = self.new.last_class(t);
        let level = self.new.level() as i32;
        let con = modifier(self.new.abilities[2]) as i32;
        let wis = modifier(self.new.abilities[4]) as i32;
        let hit_die = def.map_or(0, |d| d.hit_die) as i8 as i32;
        let gained = (hit_die + con + level * (con - self.server_mods[0] as i32)) as i8;
        let gained = if gained < 2 { 1 } else { gained };
        self.new.hit_points = self.old.hit_points.wrapping_add(hit_die as i16);
        self.new.max_hit_points = self.old.max_hit_points.wrapping_add(gained as i16);
        self.new.current_hit_points = self.old.current_hit_points.wrapping_add(gained as i16);
        let mut force = None;
        if is_jedi(class) {
            let die = def.map_or(0, |d| d.force_die) as i8 as i32;
            let f = (die + wis + level * (wis - self.server_mods[1] as i32)) as i8;
            let f = if f < 2 { 1 } else { f };
            self.new.force_points = self.old.force_points.wrapping_add(die as i16);
            self.new.max_force_points = self.old.max_force_points.wrapping_add(f as i16);
            force = Some(self.new.max_force_points);
        }
        self.new.set_fort(t);
        self.new.set_will(t);
        self.new.set_reflex(t);
        Shown { vitality: self.new.max_hit_points, defense: self.new.armor_class, fort: self.new.fort, reflex: self.new.reflex, will: self.new.will, force }
    }

    /// : the next step the level has, its stats reset to the copy's first
    /// (entering a step undoes it).
    pub fn forward(&mut self, t: &Tables) {
        self.go(t, 1);
    }

    /// : the previous step (none before the first: the caller cancels).
    pub fn back(&mut self, t: &Tables) -> bool {
        if self.step == self.first {
            return false;
        }
        self.go(t, -1);
        true
    }

    fn go(&mut self, t: &Tables, by: i32) {
        let mut c = self.step + by;
        while (0..STEPS as i32).contains(&c) && !self.steps[c as usize] {
            c += by;
        }
        if !(0..STEPS as i32).contains(&c) {
            return;
        }
        match c as usize {
            STEP_ABILITIES => self.reset_abilities(t),
            STEP_SKILLS => self.reset_skills(t),
            STEP_FEATS => self.reset_feats(),
            STEP_POWERS => self.reset_powers(),
            _ => {}
        }
        self.step = c;
    }

    /// : the copy's base abilities through the setters, the saves, the hit points
    /// and Force points.
    pub fn reset_abilities(&mut self, t: &Tables) {
        let b = self.old.base;
        let s = &mut self.new;
        s.set_str(t, b[0]);
        s.set_cha(t, b[5]);
        s.set_int(t, b[3]);
        s.set_wis(t, b[4]);
        s.set_con(t, b[2]);
        s.set_dex(t, b[1], true);
        s.set_fort(t);
        s.set_will(t);
        s.set_reflex(t);
        s.hit_points = self.old.hit_points;
        s.current_hit_points = self.old.current_hit_points;
        s.max_force_points = self.old.max_force_points;
        s.force_points = self.old.force_points;
    }

    /// : the copy's skill points and ranks.
    pub fn reset_skills(&mut self, t: &Tables) {
        self.new.skill_points = self.old.skill_points;
        for i in 0..t.skill_count() {
            let r = self.old.skill_ranks.get(i).copied().unwrap_or(0);
            self.new.set_skill_rank(t, i as u16, r);
        }
    }

    /// : the feats cleared and the copy's added again.
    pub fn reset_feats(&mut self) {
        self.new.clear_feats();
        for &f in &self.old.feats {
            if !self.new.feats.contains(&f) {
                self.new.feats.push(f);
            }
        }
    }

    /// : the known powers cleared and the copy's added again.
    pub fn reset_powers(&mut self) {
        self.new.known = [Vec::new(), Vec::new()];
        for slot in 0..self.old.class_count {
            for &p in &self.old.known[slot as usize] {
                self.new.add_known(slot, p);
            }
        }
    }

    /// then : without a feats step the granted feats (again: already
    /// added), without a powers step the automatic powers; then the message, from the copy
    /// and the edited stats. Returns the message's content, the new level and the feat count
    /// difference the writer sends.
    pub fn finish(&mut self, t: &Tables) -> (FinishedLevel, u8, u8) {
        if !self.steps[STEP_FEATS] {
            self.new.grant_level_feats(t, false);
        }
        if !self.steps[STEP_POWERS] {
            automatic_powers(&mut self.new);
        }
        let (old, new) = (&self.old, &self.new);
        let class = new.class(new.class_count.wrapping_sub(1));
        let level = new.level();
        let ability = if level.is_multiple_of(4) { (0..6).find(|&i| old.base[i] < new.base[i]).map(|i| i as u8) } else { None };
        let mut skills = Vec::new();
        for i in 0..t.skill_count() {
            let (a, b) = (old.skill_ranks.get(i).copied().unwrap_or(0) as i8, new.skill_ranks.get(i).copied().unwrap_or(0) as i8);
            if a != b {
                skills.push((i as u8, b.wrapping_sub(a)));
            }
        }
        let feats: Vec<u16> = new.feats.iter().copied().filter(|&f| !(f != 0xffff && old.has_feat(f))).collect();
        let delta = (new.feats.len() as u32 & 0xffff).wrapping_sub(old.feats.len() as u32 & 0xffff) as u8;
        let slot = new.class_count.wrapping_sub(1) as usize;
        let empty = Vec::new();
        let (ok, nk) = (old.known.get(slot).unwrap_or(&empty), new.known.get(slot).unwrap_or(&empty));
        let known: Vec<i32> = nk.iter().copied().filter(|p| !ok.contains(p)).collect();
        let removed: Vec<i32> = ok.iter().copied().filter(|p| !nk.contains(p)).collect();
        (FinishedLevel { class, ability, skills, skill_points: new.skill_points, feats, known, removed }, level, delta)
    }
}

/// What sends (tsl-net's `toserver::levelup::LevelUp` carries the same).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FinishedLevel {
    pub class: u8,
    pub ability: Option<u8>,
    pub skills: Vec<(u8, i8)>,
    pub skill_points: u16,
    pub feats: Vec<u16>,
    pub known: Vec<i32>,
    pub removed: Vec<i32>,
}

// --- The powers chart (CSWGuiSkillFlowChart) ---------------------------------------------------------

/// : a spell's first Force priority:
/// thousands the kind (FORCEFRIENDLY 3000, FORCEPASSIVE 2000, FORCEHOSTILE 1000), the tens the
/// line of powers, the units the tier (0 the first power of the line).
pub fn priority(sp: &rules_load::Spell) -> u32 {
    sp.priorities.first().map_or(u32::MAX, |&v| v as u32)
}

/// The tier (unsigned, as the game divides), the kind (signed / 1000) and the line ((the value
/// less its thousands, unsigned) / 10, signed).
fn tier(v: u32) -> u32 {
    v % 10
}
fn kind_of(v: u32) -> i32 {
    (v as i32) / 1000
}
fn line_of(v: u32) -> i32 {
    (v.wrapping_sub((v / 1000).wrapping_mul(1000)) as i32) / 10
}

/// : the powers (UserType 1 or 6, with a name) ordered by tier, then kind from the
/// highest, then line; each inserted before the first it sorts ahead of (equal ones keep the
/// table's order).
pub fn power_order(spells: &[rules_load::Spell]) -> Vec<i32> {
    let mut out: Vec<i32> = Vec::new();
    for (id, sp) in spells.iter().enumerate() {
        if !(sp.user_type == 1 || sp.user_type == 6) || sp.name == 0 {
            continue;
        }
        let a = priority(sp);
        let at = out.iter().position(|&e| {
            let e = priority(&spells[e as usize]);
            tier(e) > tier(a) || (tier(e) == tier(a) && (kind_of(e) < kind_of(a) || (kind_of(e) == kind_of(a) && line_of(e) > line_of(a))))
        });
        match at {
            Some(i) => out.insert(i, id as i32),
            None => out.push(id as i32),
        }
    }
    out
}

/// CSWGuiSkillFlowChart::CreatePowerChart(stats, level_up): a row per first-tier power
/// (the ordered list read until the first power of a later tier) the last class has a level for
/// (the level up) or the stats know (the abilities screen), with the second and third tiers of
/// its line (the same kind and line, tiers 1 and 2; the level up takes them known or not), -1
/// for a tier the line hasn't. (The abilities screen's secret row for a player-made character's
/// unknown 0xb0-0xb4, 0xb6, 0x10e isn't the level up's.)
pub fn power_chart(t: &Tables, s: &Stats, spells: &[rules_load::Spell], level_up: bool) -> Vec<[i32; 3]> {
    let order = power_order(spells);
    let (class, _) = s.last_class(t);
    let mut rows = Vec::new();
    for (i, &id) in order.iter().enumerate() {
        let sp = &spells[id as usize];
        let v = priority(sp);
        if tier(v) != 0 {
            break;
        }
        let ok = !level_up || Powers::level_for(sp, class) != 0xff;
        if !(ok && (level_up || s.knows(id))) {
            continue;
        }
        let (mut second, mut third) = (-1, -1);
        for &j in &order[i + 1..] {
            if second != -1 && third != -1 {
                break;
            }
            if !level_up && !s.knows(j) {
                continue;
            }
            let u = priority(&spells[j as usize]);
            if kind_of(u) == kind_of(v) && line_of(u) == line_of(v) {
                match tier(u) {
                    1 => second = j,
                    2 => third = j,
                    _ => {}
                }
            }
        }
        rows.push([id, second, third]);
    }
    rows
}

pub fn abilities_power_chart(s: &Stats, spells: &[rules_load::Spell], player_created: bool) -> Vec<([i32; 3], bool)> {
    let order = power_order(spells);
    let mut rows = Vec::new();
    for (i, &id) in order.iter().enumerate() {
        let v = priority(&spells[id as usize]);
        if tier(v) != 0 {
            break;
        }
        if !s.knows(id) {
            if player_created && matches!(id, 0xb0..=0xb4 | 0xb6 | 0x10e) {
                rows.push(([id, -1, -1], true));
            }
            continue;
        }
        let (mut second, mut third) = (-1, -1);
        for &j in &order[i + 1..] {
            if second != -1 && third != -1 {
                break;
            }
            if !s.knows(j) {
                continue;
            }
            let u = priority(&spells[j as usize]);
            if kind_of(u) == kind_of(v) && line_of(u) == line_of(v) {
                match tier(u) {
                    1 => second = j,
                    2 => third = j,
                    _ => {}
                }
            }
        }
        rows.push(([id, second, third], false));
    }
    rows
}

pub fn level_up_class_text(classes: &[u8]) -> Vec<u8> {
    let right = |s: &[u8], count: i64| -> Vec<u8> {
        if s.is_empty() || count < 0 {
            return Vec::new();
        }
        let n = (count as usize).min(s.len());
        s[s.len() - n..].to_vec()
    };
    let left = |s: &[u8], count: i64| -> Vec<u8> {
        if s.is_empty() || count < 0 {
            return Vec::new();
        }
        s[..(count as usize).min(s.len())].to_vec()
    };
    let find = |s: &[u8], c: u8| s.iter().position(|&b| b == c).map_or(-1, |i| i as i64);
    let after_newline = right(classes, classes.len() as i64 - find(classes, b'\n') - 1);
    left(&after_newline, find(&after_newline, b'('))
}

#[cfg(test)]
mod class_text_tests {
    use super::level_up_class_text as text;

    #[test]
    fn the_class_text_is_cut_after_the_newline_and_before_the_bracket() {
        // One class: no newline (Find answers -1, Right takes it all), the bracket cuts " (3)" to the space before it.
        assert_eq!(text(b"Jedi Guardian (3)"), b"Jedi Guardian ");
        // Two classes: the second one's.
        assert_eq!(text(b"Jedi Guardian (3)\nJedi Weapon Master (2)"), b"Jedi Weapon Master ");
        // Three: everything after the first newline, then up to the first bracket: the second again.
        assert_eq!(text(b"A (1)\nB (2)\nC (3)"), b"B ");
        // No bracket: Left refuses the negative count, the text is empty.
        assert_eq!(text(b"Guardian"), b"");
        assert_eq!(text(b"Guardian\nWeapon Master"), b"");
        // A bracket first: nothing before it.
        assert_eq!(text(b"(3)"), b"");
        // Empty: Right and Left answer empty for an empty string.
        assert_eq!(text(b""), b"");
        // A newline last: the text after it is empty.
        assert_eq!(text(b"A (1)\n"), b"");
    }
}
