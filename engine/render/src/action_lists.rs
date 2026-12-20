//! The HUD's action lists (CSWGuiMainInterface + i x 0xc, seven CExoArrayLists of
//! 0x3c-byte entries) as PopulateMenus builds them for the party leader through
//! and how the six action slots choose and scroll through them.
//!
//! What is pure lives here; redemption hud_actions.rs reads the leader from tsl-sim.

/// An entry's id: a spell's row | 0x20000000, an item's object id |
/// 0x40000000 (CreateUsableItemEntry).
pub const SPELL_ENTRY: u32 = 0x2000_0000;
pub const ITEM_ENTRY: u32 = 0x4000_0000;

pub const WHY_FORCE_POINTS: u32 = 2;
pub const WHY_FORBIDDEN_ITEM: u32 = 4;
pub const WHY_REQUIRED_ITEM: u32 = 6;
pub const WHY_RANGE: u32 = 8;
pub const WHY_HIT_POINTS: u32 = 0xe;

/// `param_7` from the HUD's callers: 1e-4, the squared distance a
/// power's SecondaryRange must stay under.
pub const HUD_TARGET_D2: f32 = 1.0e-4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Act {
    /// No callback: the slot does nothing (CSWGuiScriptSelect's rows of another
    /// AI state, a list nobody filled).
    #[default]
    None,
    Cast,
    HostileCast,
    /// : a feat attack.
    FeatAttack,
    /// : the plain attack (6/2 with WORD 0, combat mode on).
    Attack,
    Throw,
    /// : an item used on the object (6/9); CreateUsableItemEntry's entries of kinds
    /// 2 and 4.
    UseItem,
    /// : CreateUsableItemEntry's medical items (kind 1): the "use this item on a
    /// party member" choice (not modelled).
    Medical,
    Form,
    Bash,
    DoorSaber,
    Security,
    SecurityItem,
    /// : a plot item used on a placeable.
    PlotItem,
    /// : a mine (trap kit) set on a door or a placeable.
    SetMine,
    DisableMine,
    RecoverMine,
    Implant,
    /// : CSWGuiScriptSelect's AI behaviour.
    AiScript,
}

/// One list entry (the fields the HUD reads).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Entry {
    /// +8.
    pub id: u32,
    /// (a CResRef: lower case as the 2DA cells give it).
    pub icon: String,
    /// : bit 0 usable, bits 1-4 the reason it isn't.
    pub flags: u32,
    /// : the callback.
    pub act: Act,
    /// : the object the callback is called on (the target, or the player for its own
    /// entries).
    pub target: u32,
    /// : the stack size the name shows as " (%d)".
    pub count: i32,
    /// +0: the name, as far as the builders here know it (the rest show none).
    pub name: Name,
    /// +0: the name's text as the game's builder wrote it (hud_builders.rs), when the entry came
    /// from one; it wins over `name`.
    pub text: Option<String>,
}

/// What an entry's name (+0) is made from: a talk table string (a power's spells.2da Name through
/// GetGUIString), or the item the entry is for (CreateUsableItemEntry's text, from the item's
/// localized name; `equipped` is its fourth argument).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Name {
    #[default]
    None,
    Strref(u32),
    Item { equipped: bool },
    /// The item's own localized name, as it is (a creature's grenades, : the
    /// stack size shows through the entry's ).
    Plain,
    /// name: the item's name, then
    /// `Format("%s (%d)")` with the stack when it is above 1.
    Counted,
    /// A feat: GetGUIString of the feat's name strref, with " (" + GUI 0x9475 + ")"
    /// after it when the target of the entry is the player character itself (`own`).
    Feat { strref: u32, own: bool },
}

/// The tutorial-free name builder CreateUsableItemEntry and the hud shell agree on:
/// the item's name, then the CExoString::Format of its stack and `equipped` flag
/// (hud_names::item_entry_text), and whether the text goes through ParseStr (it holds a `<`
/// or a `{`). `stack` is the item's.
pub fn usable_entry_name(name: &str, stack: i32, equipped: bool, equipped_label: &str) -> (String, bool) {
    let text = crate::hud_names::item_entry_text(name, stack, equipped, equipped_label);
    let parse = crate::hud_names::needs_parsing(&text);
    (text, parse)
}

/// name text: the item's name, with " (stack)" after it when the stack is above 1.
pub fn counted_entry_name(name: &str, stack: i32) -> String {
    if stack > 1 { format!("{name} ({stack})") } else { name.to_string() }
}

/// name for a feat: the feat's own name, with the "self" label in parentheses when
/// the entry's target is the player character.
pub fn feat_entry_name(name: &str, own: bool, own_label: &str) -> String {
    if own { format!("{name} ({own_label})") } else { name.to_string() }
}

impl Entry {
    /// A new entry as the array's constructor leaves it ( → :
    /// bit 0 set, bits 1-4 clear) with its id and icon.
    pub fn new(id: u32, icon: &str) -> Entry {
        Entry { id, icon: icon.to_string(), flags: 1, ..Default::default() }
    }

    /// The same with its callback and object.
    pub fn with(id: u32, icon: &str, act: Act, target: u32) -> Entry {
        Entry { act, target, ..Entry::new(id, icon) }
    }

    pub fn usable(&self) -> bool {
        self.flags & 1 != 0
    }

    pub fn why(&self) -> u32 {
        (self.flags >> 1) & 0xf
    }
}

pub fn why_message(why: u32) -> Option<u32> {
    match why {
        1 => Some(0x96d5),
        2 => Some(0x96d6),
        3 => Some(0x96d7),
        4 => Some(0xa5b6),
        5 => Some(0xa602),
        6 => Some(0xbb40),
        _ => None,
    }
}

/// What reads of a spell (CSWSpell).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Power {
    /// the row (the spell id).
    pub id: u32,
    /// IconResRef.
    pub icon: String,
    /// / : the categories (FORCEHOSTILE 1000, FORCEPASSIVE 2000, FORCEFRIENDLY
    /// 3000, + value x 10 + FORCEPRIORITY).
    pub categories: Vec<i32>,
    pub exclusion: u32,
    pub forbid: u32,
    pub require: u32,
    /// Range (its first character; 0 for none).
    pub range: u8,
    /// : the Name strref (GetGUIString), -1 for none.
    pub name: i32,
}

/// arguments past the list (the HUD's two callers fill them).
#[derive(Clone, Debug, PartialEq)]
pub struct Caster {
    /// The client stats' known powers, class slot by class slot ( slots, each list at
    /// + slot x 0x20), in their order.
    pub known: Vec<u32>,
    /// The client stats' (a short): the alignment.
    pub alignment: i16,
    /// param_4: the Force points (unsigned compares).
    pub force_points: u32,
    /// param_5: powers whose Exclusion has one of these bits are left out.
    pub exclusion_mask: u32,
    /// param_6: equipped item types.
    pub item_types: u32,
    /// param_7: the squared distance to the target (HUD_TARGET_D2 for the HUD).
    pub target_d2: f32,
    /// param_9: Force Body's level (effect 0x6e's first integer), -1 without it.
    pub force_body: i32,
    /// param_10: the current hit points.
    pub hit_points: i32,
    /// param_11: the forms (spells 0x102-0x10c) only, instead of everything but them.
    pub forms: bool,
    /// param_13: Mind Trick and Confusion (0xb5, 200) left out instead of Beast Trick and
    /// Beast Confusion (0xb6, 0xb8).
    pub beast: bool,
}

/// One kept power while groups them: the rank (local_20), group (local_40)
/// spell (local_68) and id (local_58) arrays.
struct Kept {
    rank: i16,
    group: i16,
    power: usize,
    id: u32,
}

/// : the powers of category list `list` the caster knows, the
/// highest rank of each group in group order, each marked usable or not.
///
/// `cost` is Force point cost for a known power (the caller's alignment, party
/// flag, alignment zone, form and Charisma modifier); `secondary_range`
/// CSWRules float for a Range letter (ranges.2da's SecondaryRange: 'P' and 'T' row 1, 'S' 2
/// 'M' 3, 'L' 4, 'W' 19; any other letter reads an uninitialised local, taken as 0 here)
/// `global` a global number.
pub fn power_list(c: &Caster, list: i32, power: &dyn Fn(u32) -> Option<Power>, cost: &dyn Fn(&Power) -> u32, secondary_range: &dyn Fn(u8) -> f32, global: &dyn Fn(&str) -> i8) -> Vec<Entry> {
    let mut powers: Vec<Power> = Vec::new();
    let mut kept: Vec<Kept> = Vec::new();
    let alignment = c.alignment as i32;
    for &id in &c.known {
        let Some(p) = power(id) else { continue };
        let mut keep = p.exclusion & c.exclusion_mask == 0;
        if (id == 0xb5 || id == 200) && c.beast {
            keep = false;
        } else if (id == 0xb6 || id == 0xb8) && !c.beast {
            keep = false;
        }
        let gate = match id {
            200 => Some("000_Human_Conf_Active"),
            0xb8 => Some("000_Beast_Conf_Active"),
            0x10d => Some("000_Droid_Conf_Active"),
            _ => None,
        };
        if let Some(name) = gate
            && global(name) > 0
        {
            keep = false;
        }
        if (0x90..=0x95).contains(&id) {
            // Crush Opposition: not above alignment 40.
            if alignment > 0x28 {
                keep = false;
            }
        } else if (0xa7..0xad).contains(&id) && alignment < 0x3c {
            // Inspire Followers: alignment 60 and up.
            keep = false;
        }
        let form = (0x102..0x10d).contains(&id);
        if form != c.forms {
            keep = false;
        }
        if !keep {
            continue;
        }
        let at = powers.len();
        powers.push(p);
        for &cat in &powers[at].categories {
            let u = cat as u32;
            let rank = (u - (u / 10) * 10) as i16;
            let group = ((u.wrapping_sub((u / 1000).wrapping_mul(1000))) as i32 / 10) as i16;
            if cat / 1000 != list {
                continue;
            }
            let mut found = false;
            let mut i = 0;
            while i < kept.len() && !found {
                if group == 0x11 {
                    // Inspire Followers IV-VI take the place of I-III's group.
                    if kept[i].group == 0x10 {
                        found = true;
                        kept[i] = Kept { rank, group: 0x11, power: at, id };
                    }
                } else if group == 0x15 && kept[i].group == 0x14 {
                    found = true;
                    kept[i] = Kept { rank, group: 0x15, power: at, id };
                }
                if !found && kept[i].group == group {
                    found = true;
                    if kept[i].rank < rank {
                        kept[i].rank = rank;
                        kept[i].power = at;
                        kept[i].id = id;
                    }
                } else if group < kept[i].group {
                    found = true;
                    kept.insert(i, Kept { rank, group, power: at, id });
                }
                i += 1;
            }
            if !found {
                kept.push(Kept { rank, group, power: at, id });
            }
        }
    }
    kept.iter()
        .map(|k| {
            let p = &powers[k.power];
            let mut e = Entry::new(k.id | SPELL_ENTRY, &p.icon);
            e.name = if p.name >= 0 { Name::Strref(p.name as u32) } else { Name::None };
            let mut usable = true;
            let why = |flags: &mut u32, code: u32| *flags = (*flags & 0xffff_ffe1) | code;
            if c.force_body == -1 {
                if c.force_points < cost(p) {
                    usable = false;
                    why(&mut e.flags, WHY_FORCE_POINTS);
                }
            } else {
                let total = cost(p) as i32;
                let percent = match c.force_body {
                    0 => 50,
                    1 => 40,
                    2 => 30,
                    _ => 0,
                };
                let paid = total.wrapping_mul(percent) / 100;
                if c.force_points < total.wrapping_sub(paid) as u32 {
                    usable = false;
                    why(&mut e.flags, WHY_FORCE_POINTS);
                } else if c.hit_points.wrapping_sub(paid) < 1 {
                    usable = false;
                    why(&mut e.flags, WHY_HIT_POINTS);
                }
            }
            let r = secondary_range(p.range);
            // fcompp of param_7 against r x r: flagged unless param_7 is greater (or unordered).
            if c.target_d2 <= r * r {
                usable = false;
                why(&mut e.flags, WHY_RANGE);
            }
            if p.forbid & c.item_types != 0 {
                usable = false;
                why(&mut e.flags, WHY_FORBIDDEN_ITEM);
            }
            if usable && p.require & c.item_types != p.require {
                usable = false;
                why(&mut e.flags, WHY_REQUIRED_ITEM);
            }
            e.flags = (e.flags & !1) | u32::from(usable);
            e
        })
        .collect()
}

pub const FEAT_IMPLANT_SWITCHING: u16 = 0xcb;
/// four entries in its order: the id (+8), the icon, the GUI string of
/// the name. The ids are 0x408 + CANDEROUS_CUR_IMPLANT - 1, so the third entry
/// is implant 4 and the fourth implant 3.
pub const IMPLANTS: [(u32, &str, u32); 4] = [(0x408, "ii_implant1_001", 0xbd2d), (0x409, "ii_implant3_003", 0xbd2e), (0x40b, "ii_implant2_002", 0xbd2f), (0x40a, "ii_implant3_004", 0xbd30)];

/// fix of the global CANDEROUS_CUR_IMPLANT (read as a signed char): any value
/// but 1-4 is set to 1 before the entries are built. The value to write, if any.
pub fn implant_global_fix(value: i8) -> Option<i8> {
    (!(1..=4).contains(&value)).then_some(1)
}

pub fn implant_entries(player: u32) -> Vec<Entry> {
    IMPLANTS.iter().map(|&(id, icon, name)| Entry { name: Name::Strref(name), ..Entry::with(id, icon, Act::Implant, player) }).collect()
}

pub fn rage_entry(has: &dyn Fn(u16) -> bool, icon: &dyn Fn(u16) -> Option<String>, player: u32) -> Option<Entry> {
    let (spell, feat) = [(0x111, 0xe9), (0x110, 0xe8), (0x10f, 0xe7)].into_iter().find(|&(_, f)| has(f))?;
    let icon = icon(feat)?;
    Some(Entry::with(spell | SPELL_ENTRY, &icon, Act::Cast, player))
}

/// (list 0) in its order: Implant Switching's entries (feat 0xcb), Wookiee Rage's
/// (feats 0xe7-0xe9), then friendly powers, each of those calling on
/// the player.
pub fn personal_list(player: u32, has: &dyn Fn(u16) -> bool, feat_icon: &dyn Fn(u16) -> Option<String>, powers: Vec<Entry>) -> Vec<Entry> {
    let mut out = Vec::new();
    if has(FEAT_IMPLANT_SWITCHING) {
        out.extend(implant_entries(player));
    }
    if has(0xe7) || has(0xe8) || has(0xe9) {
        out.extend(rage_entry(has, feat_icon, player));
    }
    out.extend(powers.into_iter().map(|e| Entry { act: Act::Cast, target: player, ..e }));
    out
}

/// (list 5): over the forms (list 3, no Force points, exclusion
/// items, zone, form or Charisma, Force Body -1, 0 hit points), then each entry's id without
/// the spell bit (+8 &= 0xdfffffff) and set.
pub fn form_list(known: &[u32], alignment: i16, power: &dyn Fn(u32) -> Option<Power>, cost: &dyn Fn(&Power) -> u32, secondary_range: &dyn Fn(u8) -> f32, global: &dyn Fn(&str) -> i8) -> Vec<Entry> {
    let c = Caster { known: known.to_vec(), alignment, force_points: 0, exclusion_mask: 0, item_types: 0, target_d2: HUD_TARGET_D2, force_body: -1, hit_points: 0, forms: true, beast: false };
    let mut list = power_list(&c, 3, power, cost, secondary_range, global);
    for e in &mut list {
        e.id &= 0xdfff_ffff;
    }
    list
}

/// One aiscripts.2da row as CSWGuiScriptSelect reads it: NAME_STRREF and AISTATE (None: the
/// cell isn't there, the local keeps the previous row's value).
pub type ScriptRow = (Option<i32>, Option<i32>);

/// CSWGuiScriptSelect's list: a row for every aiscripts.2da row whose
/// AISTATE isn't 10 (Defensive), its id and icon by the state: 9 0x410 "ib_aggressive", 11
/// 0x412 "ib_ranged", 12 0x413 "ib_stationary", 13 0x414 "ib_jedisupport" for a creature whose
/// last class is a Jedi class, else "ib_grenadier" (and row 4's name 0x1ec65, "Grenadier").
/// Another state leaves the entry's reset id (-1) and no icon. Returns each entry with its
/// name strref.
pub fn script_list(rows: &[ScriptRow], jedi: bool) -> Vec<(Entry, i32)> {
    let mut name = -1i32;
    let mut state = -1i32;
    let mut out = Vec::new();
    for (row, &(n, s)) in rows.iter().enumerate() {
        if let Some(n) = n {
            name = n;
        }
        if let Some(s) = s {
            state = s;
        }
        if state == 10 {
            continue;
        }
        if row == 4 && !jedi {
            name = 0x1ec65;
        }
        let (id, icon) = match state {
            9 => (0x410, "ib_aggressive"),
            0xb => (0x412, "ib_ranged"),
            0xc => (0x413, "ib_stationary"),
            0xd => (0x414, if jedi { "ib_jedisupport" } else { "ib_grenadier" }),
            _ => (u32::MAX, ""),
        };
        out.push((Entry::new(id, icon), name));
    }
    out
}

/// (on a new player character, before PopulateMenus): the slots' remembered
/// entries the leader starts with: slot 0 the implant Implant Switching has on (feat 0xcb's
/// global CANDEROUS_CUR_IMPLANT 1-4: 0x408-0x40b), slot 4 the AI state (stats, 9-13:
/// 0x410-0x414), slot 5 the active form. None leaves
/// the slot's remembered entry as it was.
pub fn leader_defaults(implant: Option<i8>, ai_state: u16, form: i32) -> [Option<u32>; 6] {
    let mut out = [None; 6];
    out[0] = match implant {
        Some(1) => Some(0x408),
        Some(2) => Some(0x409),
        Some(3) => Some(0x40a),
        Some(4) => Some(0x40b),
        _ => None,
    };
    out[4] = match ai_state {
        9..=13 => Some(0x410 + (ai_state as u32 - 9)),
        _ => None,
    };
    let form = form as u32;
    if (form as i32) > 0 {
        out[5] = Some(form & 0xdfff_ffff);
    }
    out
}

/// PopulateMenus' choice for one slot: the entry whose id is the remembered one ( +
/// slot x 4), else the list's first; None for an empty list.
pub fn pick(list: &[Entry], remembered: u32) -> Option<usize> {
    list.iter().position(|e| e.id == remembered).or((!list.is_empty()).then_some(0))
}

/// (BTN_ACTIONDOWN, the wheel down): the entry after the remembered one
/// wrapping to the first; the second when none is remembered or it isn't in the list. Only a
/// list of more than one changes the remembered id (the new one returned).
pub fn next(list: &[Entry], remembered: u32) -> Option<u32> {
    if list.is_empty() {
        return None;
    }
    let mut at = None;
    if remembered != u32::MAX
        && let Some(i) = list.iter().position(|e| e.id == remembered)
    {
        at = Some(if i + 1 < list.len() { i + 1 } else { 0 });
    }
    (list.len() > 1).then(|| list[at.unwrap_or(1)].id)
}

/// (BTN_ACTIONUP, the wheel up): the entry before the remembered one, wrapping
/// to the last; the last when none is remembered or it isn't in the list.
pub fn previous(list: &[Entry], remembered: u32) -> Option<u32> {
    if list.is_empty() {
        return None;
    }
    let last = list.len() - 1;
    let mut at = None;
    if remembered != u32::MAX
        && let Some(i) = list.iter().position(|e| e.id == remembered)
    {
        at = Some(if i < 1 { last } else { i - 1 });
    }
    (list.len() > 1).then(|| list[at.unwrap_or(last)].id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A friendly power: FORCEFRIENDLY `value`, FORCEPRIORITY `priority` (3000 + value x 10 +
    /// priority, as CSWSpellArray::Load forms it), range 'P', base cost `fp`.
    fn friendly(id: u32, value: i32, priority: i32) -> Power {
        Power { id, icon: format!("ip_{id}"), categories: vec![3000 + value * 10 + priority], range: b'P', name: -1, ..Default::default() }
    }

    fn caster(known: &[u32]) -> Caster {
        Caster { known: known.to_vec(), alignment: 50, force_points: 100, exclusion_mask: 0, item_types: 0, target_d2: HUD_TARGET_D2, force_body: -1, hit_points: 50, forms: false, beast: false }
    }

    /// ranges.2da's SecondaryRange as the CSWRules constructor keeps it: rows 0-4 are 0 and
    /// row 19 (SpellRngThrow) 5.
    fn secondary(letter: u8) -> f32 {
        if letter == b'W' { 5.0 } else { 0.0 }
    }

    fn list(c: &Caster, powers: &[Power], cost: u32) -> Vec<Entry> {
        let find = |id: u32| powers.iter().find(|p| p.id == id).cloned();
        power_list(c, 3, &find, &|_| cost, &secondary, &|_| 0)
    }

    /// Spells 8 / 34 / 37 (Speed Burst, Knight Speed, Speed Mastery: FORCEFRIENDLY 2, priority
    /// 0, 1, 2) and 28 / 10 (Heal, Cure: FORCEFRIENDLY 0, priority 1, 0): one entry per group,
    /// the highest priority, groups in order whatever the order known.
    #[test]
    fn powers_keep_the_best_of_each_group_in_group_order() {
        let powers = [friendly(8, 2, 0), friendly(34, 2, 1), friendly(37, 2, 2), friendly(28, 0, 1), friendly(10, 0, 0)];
        let got = list(&caster(&[34, 8, 37, 10, 28]), &powers, 10);
        assert_eq!(got.iter().map(|e| e.id).collect::<Vec<_>>(), vec![28 | SPELL_ENTRY, 37 | SPELL_ENTRY]);
        assert!(got.iter().all(|e| e.flags == 1));
        // A lower rank after a higher one doesn't replace it.
        let got = list(&caster(&[37, 8]), &powers, 10);
        assert_eq!(got.iter().map(|e| e.id).collect::<Vec<_>>(), vec![37 | SPELL_ENTRY]);
    }

    /// Group 0x11 replaces 0x10 whatever the ranks (Inspire Followers IV over I), 0x15 replaces
    /// 0x14; a 0x10 learnt after 0x11 is inserted before it.
    #[test]
    fn the_second_inspire_group_takes_the_firsts_place() {
        let mut c = caster(&[0xa7, 0xaa]);
        c.alignment = 60;
        let powers = [friendly(0xa7, 16, 2), friendly(0xaa, 17, 0), friendly(300, 20, 2), friendly(301, 21, 0)];
        let got = list(&c, &powers, 10);
        assert_eq!(got.iter().map(|e| e.id & 0xffff).collect::<Vec<_>>(), vec![0xaa]);
        c.known = vec![0xaa, 0xa7];
        let got = list(&c, &powers, 10);
        assert_eq!(got.iter().map(|e| e.id & 0xffff).collect::<Vec<_>>(), vec![0xa7, 0xaa]);
        c.known = vec![300, 301];
        assert_eq!(list(&c, &powers, 10).iter().map(|e| e.id & 0xffff).collect::<Vec<_>>(), vec![301]);
    }

    /// the game's exclusions: Inspire Followers (0xa7-0xac) below alignment 60, Crush
    /// Opposition (0x90-0x95) above 40, the forms (0x102-0x10c) unless only forms are asked
    /// Beast Trick / Beast Confusion without param_13, Confusion while its global is on, an
    /// Exclusion bit of param_5, and another list's categories.
    #[test]
    fn the_exclusions() {
        let mut powers = vec![friendly(0xa7, 16, 0), friendly(0x90, 1, 0), friendly(0x102, 22, 0), friendly(0xb8, 3, 0), friendly(200, 4, 0), friendly(5, 5, 0)];
        powers[5].exclusion = 2;
        let mut hostile = friendly(6, 6, 0);
        hostile.categories = vec![1060];
        powers.push(hostile);
        let ids: Vec<u32> = powers.iter().map(|p| p.id).collect();
        let mut c = caster(&ids);
        c.alignment = 40;
        c.exclusion_mask = 2;
        let find = |id: u32| powers.iter().find(|p| p.id == id).cloned();
        let on = |name: &str| if name == "000_Human_Conf_Active" { 1 } else { 0 };
        let got: Vec<u32> = power_list(&c, 3, &find, &|_| 1, &secondary, &on).iter().map(|e| e.id & 0xffff).collect();
        assert_eq!(got, vec![0x90]);
        c.alignment = 60;
        c.exclusion_mask = 0;
        c.beast = true;
        let got: Vec<u32> = power_list(&c, 3, &find, &|_| 1, &secondary, &|_| 0).iter().map(|e| e.id & 0xffff).collect();
        assert_eq!(got, vec![0xb8, 5, 0xa7]);
        c.alignment = 41;
        c.forms = true;
        let got: Vec<u32> = power_list(&c, 3, &find, &|_| 1, &secondary, &|_| 0).iter().map(|e| e.id & 0xffff).collect();
        assert_eq!(got, vec![0x102]);
        let forms = form_list(&ids, 41, &find, &|_| 0, &secondary, &|_| 0);
        assert_eq!(forms, vec![Entry::new(0x102, "ip_258")]);
    }

    /// names each entry by GetGUIString of the spell's Name; a spell with no
    /// name (-1) leaves the entry's name unset.
    #[test]
    fn a_power_entry_is_named_by_its_spell() {
        let mut c = caster(&[0x90]);
        c.alignment = 40;
        c.exclusion_mask = 2;
        let names = |name: i32| {
            let mut p = friendly(0x90, 1, 0);
            p.name = name;
            let find = |id: u32| (id == 0x90).then(|| p.clone());
            power_list(&c, 3, &find, &|_| 1, &secondary, &|_| 0).iter().map(|e| e.name).collect::<Vec<_>>()
        };
        assert_eq!(names(0x1234), vec![Name::Strref(0x1234)]);
        assert_eq!(names(-1), vec![Name::None]);
    }

    /// The marks: Force points short of the cost (2); under Force Body (level 1: 40% paid in
    /// hit points) the rest against the Force points, then the hit points left (0xe); a
    /// SecondaryRange whose square reaches 1e-4 (8: 'W', 5 m); a forbidden item type (4); a
    /// required one missing (6, only while still usable).
    #[test]
    fn why_a_power_is_greyed() {
        let mut p = friendly(1, 0, 0);
        let mut c = caster(&[1]);
        c.force_points = 9;
        assert_eq!(list(&c, std::slice::from_ref(&p), 10)[0].flags, WHY_FORCE_POINTS);
        c.force_points = 10;
        assert_eq!(list(&c, std::slice::from_ref(&p), 10)[0].flags, 1);
        // Force Body level 1 on a cost of 25: 10 paid in hit points, 15 in Force points.
        c.force_body = 1;
        c.force_points = 14;
        assert_eq!(list(&c, std::slice::from_ref(&p), 25)[0].flags, WHY_FORCE_POINTS);
        c.force_points = 15;
        c.hit_points = 10;
        assert_eq!(list(&c, std::slice::from_ref(&p), 25)[0].flags, WHY_HIT_POINTS);
        c.hit_points = 11;
        assert_eq!(list(&c, std::slice::from_ref(&p), 25)[0].flags, 1);
        // A level the table doesn't know pays nothing in hit points, but the hit points must
        // still be 1 or more.
        c.force_body = 7;
        c.force_points = 25;
        c.hit_points = 0;
        assert_eq!(list(&c, std::slice::from_ref(&p), 25)[0].flags, WHY_HIT_POINTS);
        c.hit_points = 1;
        assert_eq!(list(&c, std::slice::from_ref(&p), 25)[0].flags, 1);
        c.force_body = -1;
        // Negative Force points compare unsigned: never short.
        c.force_points = -5i32 as u32;
        assert_eq!(list(&c, std::slice::from_ref(&p), 25)[0].flags, 1);
        c.force_points = 100;
        p.range = b'W';
        assert_eq!(list(&c, std::slice::from_ref(&p), 1)[0].flags, WHY_RANGE);
        p.range = b'P';
        p.forbid = 0x3f;
        c.item_types = 2;
        assert_eq!(list(&c, std::slice::from_ref(&p), 1)[0].flags, WHY_FORBIDDEN_ITEM);
        p.forbid = 0;
        p.require = 0x41;
        assert_eq!(list(&c, std::slice::from_ref(&p), 1)[0].flags, WHY_REQUIRED_ITEM);
        c.item_types = 0x41;
        assert_eq!(list(&c, std::slice::from_ref(&p), 1)[0].flags, 1);
        // The later marks replace the earlier ones' bits: short of Force points and a thrown
        // range is marked 8.
        p.range = b'W';
        c.force_points = 0;
        assert_eq!(list(&c, std::slice::from_ref(&p), 1)[0].flags, WHY_RANGE);
    }

    /// aiscripts.2da's five rows (Aggressive 9, Defensive 10, RangedSupport 11, Stationary 12,
    /// Support 13): Defensive left out, Support named Grenadier (0x1ec65) for a non-Jedi.
    #[test]
    fn the_ai_behaviours() {
        let rows: Vec<ScriptRow> = vec![(Some(123703), Some(9)), (Some(123704), Some(10)), (Some(123705), Some(11)), (Some(123706), Some(12)), (Some(126013), Some(13))];
        let got = script_list(&rows, false);
        assert_eq!(got.iter().map(|(e, n)| (e.id, e.icon.as_str(), *n)).collect::<Vec<_>>(), vec![(0x410, "ib_aggressive", 123703), (0x412, "ib_ranged", 123705), (0x413, "ib_stationary", 123706), (0x414, "ib_grenadier", 0x1ec65)]);
        let got = script_list(&rows, true);
        assert_eq!((got[3].0.icon.as_str(), got[3].1), ("ib_jedisupport", 126013));
        // A missing cell keeps the previous row's value.
        let got = script_list(&[(Some(5), Some(9)), (None, None)], true);
        assert_eq!(got.iter().map(|(e, n)| (e.id, *n)).collect::<Vec<_>>(), vec![(0x410, 5), (0x410, 5)]);
    }

    /// CreateUsableItemEntry's names through the agreed builder, and a feat's with the self label.
    #[test]
    fn the_entry_names() {
        assert_eq!(usable_entry_name("Medpac", 1, false, "self"), ("Medpac ".to_string(), false));
        assert_eq!(usable_entry_name("Medpac", 3, true, "equipped"), ("Medpac (equipped) (3)".to_string(), false));
        assert_eq!(usable_entry_name("Frag <Grenade>", 2, false, "x"), ("Frag <Grenade> (2)".to_string(), true));
        assert_eq!(feat_entry_name("Flurry", true, "self"), "Flurry (self)");
        assert_eq!(feat_entry_name("Flurry", false, "self"), "Flurry");
        assert_eq!(counted_entry_name("Frag", 1), "Frag");
        assert_eq!(counted_entry_name("Frag", 4), "Frag (4)");
    }

    #[test]
    fn the_leaders_remembered_entries() {
        assert_eq!(leader_defaults(Some(3), 12, 0x2000_0105), [Some(0x40a), None, None, None, Some(0x413), Some(0x105)]);
        assert_eq!(leader_defaults(Some(0), 8, 0), [None; 6]);
        assert_eq!(leader_defaults(None, 14, -1), [None; 6]);
    }

    /// The install's spells.2da through CSWSpellArray::Load (tsl-world's rules_load) and the
    /// grouping: Cure (10, FORCEFRIENDLY 0 / priority 0), Heal (28, 0 / 1) and Master Heal (134,
    /// 0 / 2) are one group, Speed Burst (8, 2 / 0) and Knight Speed (34, 2 / 1) another, Force
    /// Armor (17, 1 / 2) a third, the hostile Force Push (Crush Opposition I, 144) none of list
    /// 3; Shii-Cho and Ataru (258, 261) only in the forms. Force Armor forbids the armour types
    /// (ForbidItemMask 0x3f): with heavy armour (type 0x24, bit 0x20) on it is greyed (4).
    #[test]
    fn the_install_spells_in_game_groups() {
        let Some(game) = crate::steam_install() else { return };
        let install = tsl_formats::Install::open(&game).expect("the install");
        let ext = tsl_formats::ResType::from_extension("2da").expect("2da");
        let mut read = |name: &str| install.bif_resource(&name.to_ascii_lowercase(), ext).ok().flatten();
        let rules = tsl_world::tables::LevelRules::load(&mut read).expect("the level rules");
        let power = |id: u32| {
            let s = rules.spells.get(id as usize)?;
            let end = s.icon.iter().position(|&b| b == 0).unwrap_or(16);
            Some(Power { id, icon: String::from_utf8_lossy(&s.icon[..end]).to_ascii_lowercase(), categories: s.priorities.clone(), exclusion: s.exclusion as u32, forbid: s.forbid_mask as u32, require: s.require_mask as u32, range: s.range.first().copied().unwrap_or(0), name: s.name })
        };
        let known = [10, 8, 144, 28, 17, 134, 34, 258, 261];
        let mut c = caster(&known);
        c.alignment = 30;
        c.item_types = 0x20;
        let got = power_list(&c, 3, &power, &|_| 5, &secondary, &|_| 0);
        let shown: Vec<(u32, &str, u32)> = got.iter().map(|e| (e.id & 0xffff, e.icon.as_str(), e.flags)).collect();
        assert_eq!(shown, vec![(134, "ip_masterheal", 1), (17, "ip_armor", WHY_FORBIDDEN_ITEM), (34, "ip_knightspeed", WHY_FORBIDDEN_ITEM)]);
        let forms = form_list(&known, 30, &power, &|_| 0, &secondary, &|_| 0);
        assert_eq!(forms.iter().map(|e| (e.id, e.icon.as_str())).collect::<Vec<_>>(), vec![(258, "ifrm_saber01"), (261, "ifrm_saber04")]);
    }

    /// list 0: Implant Switching's four entries in the game's order (0x408, 0x409
    /// 0x40b, 0x40a: ii_implant1_001, ii_implant3_003, ii_implant2_002, ii_implant3_004), then
    /// Wookiee Rage's highest feat as spell 0x111/0x110/0x10f with the feat's icon, forced usable
    /// then the powers; each calls (or the implant's) on the player.
    #[test]
    fn list_0_implants_and_rage_before_the_powers() {
        let feats = [0xcbu16, 0xe7, 0xe8];
        let has = |f: u16| feats.contains(&f);
        let icon = |f: u16| Some(format!("ip_feat{f:x}"));
        let mut greyed = Entry::new(28 | SPELL_ENTRY, "ip_heal");
        greyed.flags = WHY_FORCE_POINTS;
        let got = personal_list(0x46f, &has, &icon, vec![greyed]);
        let ids: Vec<(u32, &str, Act)> = got.iter().map(|e| (e.id, e.icon.as_str(), e.act)).collect();
        assert_eq!(
            ids,
            vec![
                (0x408, "ii_implant1_001", Act::Implant),
                (0x409, "ii_implant3_003", Act::Implant),
                (0x40b, "ii_implant2_002", Act::Implant),
                (0x40a, "ii_implant3_004", Act::Implant),
                (0x110 | SPELL_ENTRY, "ip_feate8", Act::Cast),
                (28 | SPELL_ENTRY, "ip_heal", Act::Cast),
            ]
        );
        assert!(got.iter().all(|e| e.target == 0x46f));
        assert_eq!(got[4].flags, 1);
        assert_eq!(got[5].flags, WHY_FORCE_POINTS);
        // Without the feats only the powers; a rage feat the table doesn't define gives nothing.
        assert_eq!(personal_list(1, &|_| false, &icon, vec![]).len(), 0);
        assert!(rage_entry(&|f| f == 0xe9, &|_| None, 1).is_none());
        assert_eq!(rage_entry(&|f| f == 0xe9 || f == 0xe7, &icon, 1).map(|e| e.id), Some(0x111 | SPELL_ENTRY));
        // CANDEROUS_CUR_IMPLANT outside 1-4 is set to 1.
        assert_eq!((implant_global_fix(0), implant_global_fix(4), implant_global_fix(5), implant_global_fix(-1)), (Some(1), None, Some(1), Some(1)));
    }

    #[test]
    fn why_an_entry_cant_be_used() {
        let msg = |flags: u32| why_message(Entry { flags, ..Default::default() }.why());
        assert_eq!(msg(WHY_FORCE_POINTS), Some(0x96d5));
        assert_eq!(msg(WHY_FORBIDDEN_ITEM), Some(0x96d6));
        assert_eq!(msg(WHY_REQUIRED_ITEM), Some(0x96d7));
        assert_eq!(msg(WHY_RANGE), Some(0xa5b6));
        assert_eq!(msg(0xa), Some(0xa602));
        assert_eq!(msg(0xc), Some(0xbb40));
        assert_eq!(msg(WHY_HIT_POINTS), None);
        assert_eq!(msg(1), None);
    }

    #[test]
    fn the_slots_choice_and_scrolling() {
        let l: Vec<Entry> = [10, 20, 30].iter().map(|&id| Entry::new(id, "")).collect();
        assert_eq!(pick(&l, 20), Some(1));
        assert_eq!(pick(&l, 99), Some(0));
        assert_eq!(pick(&[], 20), None);
        assert_eq!(next(&l, u32::MAX), Some(20));
        assert_eq!(next(&l, 99), Some(20));
        assert_eq!(next(&l, 20), Some(30));
        assert_eq!(next(&l, 30), Some(10));
        assert_eq!(previous(&l, u32::MAX), Some(30));
        assert_eq!(previous(&l, 10), Some(30));
        assert_eq!(previous(&l, 30), Some(20));
        assert_eq!(next(&l[..1], 10), None);
        assert_eq!(previous(&[], 10), None);
    }

    #[test]
    fn implant_entries_preserve_name_strrefs() {
        let entries = implant_entries(0x46f);
        assert_eq!(entries.len(), IMPLANTS.len());
        for (entry, &(_, _, strref)) in entries.iter().zip(&IMPLANTS) {
            assert_eq!(entry.name, Name::Strref(strref));
        }
    }
}
