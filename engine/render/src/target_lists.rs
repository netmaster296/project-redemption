//! - **1 (a door, or a placeable with an inventory)**: the door's or the placeable's
//! - **2 (a trigger)**: the trigger's (the mine's Disable and Recover).
//! - **3 (another creature, or a placeable without an inventory)**: a placeable that IsHostile
//! and regards the player at 10 or less takes for list 1 and (the
//! grenades) for list 2; otherwise (and list 0). A creature: nothing.

use crate::action_lists::{Act, Entry, ITEM_ENTRY, SPELL_ENTRY};

/// An entry's id for a feat.
pub const FEAT_ENTRY: u32 = 0x1000_0000;
/// The default actions' kinds the menu's own entries use (input.rs `action`).
pub const ATTACK: u32 = 0x3eb;
pub const BASH: u32 = 0x3f5;
pub const SECURITY: u32 = 0x3f3;
pub const DISABLE_MINE: u32 = 0x3f4;
pub const RECOVER_MINE: u32 = 0x402;
pub const DOOR_SABER: u32 = 0x407;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Creature { hostile: bool },
    Door,
    Placeable { inventory: bool },
    Trigger,
    Other,
}

/// : 4 a hostile creature (or any creature while GetTargetChanging), 3 another
/// creature or a placeable without an inventory, 1 a door or a container, 2 a trigger, 0 the
/// rest. `changing` is CClientExoApp::GetTargetChanging.
pub fn category(k: Kind, changing: bool) -> u32 {
    match k {
        Kind::Creature { hostile } => {
            if hostile || changing {
                4
            } else {
                3
            }
        }
        Kind::Door => 1,
        Kind::Placeable { inventory: true } => 1,
        Kind::Placeable { inventory: false } => 3,
        Kind::Trigger => 2,
        Kind::Other => 0,
    }
}

/// : the menu's kind, which row of remembered entries the slots use: 3 a
/// hostile creature, 2 another creature or a placeable without an inventory, 0 a door or a
/// container, 1 a trigger; 0xff (as a signed char, -1) for no target or anything else.
pub fn menu_kind(k: Option<Kind>, changing: bool) -> i8 {
    match k {
        None | Some(Kind::Other) => -1,
        Some(Kind::Creature { hostile }) => {
            if hostile || changing {
                3
            } else {
                2
            }
        }
        Some(Kind::Door) | Some(Kind::Placeable { inventory: true }) => 0,
        Some(Kind::Placeable { inventory: false }) => 2,
        Some(Kind::Trigger) => 1,
    }
}

/// feat chains, each : the first of the three the
/// creature has (-1 none). With a ranged weapon in the right hand (slot 0x10, its base item's
/// RangedWeapon above 0): Power Blast, Rapid Shot and Sniper Shot's; else Critical Strike
/// Flurry and Power Attack's, then feat 0xdc alone.
pub const RANGED_CHAINS: [[i32; 3]; 3] = [[0x52, 0x12, 0x1d], [0x1a, 0x5c, 0x1e], [0x4d, 0x14, 0x1f]];
pub const MELEE_CHAINS: [[i32; 3]; 4] = [[0x51, 0x13, 8], [0x35, 0x5b, 0xb], [0x53, 0x11, 0x1c], [0xdc, -1, -1]];

/// : the first feat of the three the creature has (HasFeat on the feat's low 16
/// bits), -1 when none. A -1 asks HasFeat(0xffff).
pub fn best_feat(chain: [i32; 3], has: &dyn Fn(u16) -> bool) -> i32 {
    chain.into_iter().find(|&f| has(f as u32 as u16)).unwrap_or(-1)
}

pub fn attack_list(ranged: bool, restricted: bool, has: &dyn Fn(u16) -> bool, icon: &dyn Fn(u16) -> Option<String>, target: u32) -> Vec<Entry> {
    if restricted {
        return Vec::new();
    }
    let chains: &[[i32; 3]] = if ranged { &RANGED_CHAINS } else { &MELEE_CHAINS };
    let mut out: Vec<Entry> = chains
        .iter()
        .filter_map(|&c| {
            let feat = best_feat(c, has);
            if feat == -1 {
                return None;
            }
            let icon = icon(feat as u16)?;
            Some(Entry::with(feat as u32 & 0xffff | FEAT_ENTRY, &icon, Act::FeatAttack, target))
        })
        .collect();
    out.push(Entry::with(ATTACK, "i_attack", Act::Attack, target));
    out
}

/// param_5 (the powers left out by their Exclusion bits) and param_13 (Beast
/// Trick and Beast Confusion kept instead of Mind Trick and Confusion), from the target: not a
/// creature 4; a creature of race 5 (droid) 2; of race 6 1, and the beast flag when its client
/// stats' byte is 2. `creature` is the target's.
pub fn hostile_exclusion(creature: Option<(i16, u8)>) -> (u32, bool) {
    match creature {
        None => (4, false),
        Some((5, _)) => (2, false),
        Some((6, sub)) => (1, sub == 2),
        Some(_) => (0, false),
    }
}

/// (a droid target, with feat 0xea or 0xeb): feat 0xeb gives spell 0x10d unless
/// the global `000_Droid_Conf_Active` is nonzero; then (or without 0xeb) feat 0xea gives spell
/// 0xc9. The entry (id spell | 0x20000000, the feat's icon, on the target, forced
/// usable) comes before the powers. `conf_active` is the global read as a signed char.
pub fn droid_entry(has: &dyn Fn(u16) -> bool, conf_active: i8, icon: &dyn Fn(u16) -> Option<String>, target: u32) -> Option<Entry> {
    let (spell, feat) = if has(0xeb) && conf_active == 0 {
        (0x10d, 0xeb)
    } else if has(0xea) {
        (0xc9, 0xea)
    } else {
        return None;
    };
    let icon = icon(feat)?;
    Some(Entry::with(spell | SPELL_ENTRY, &icon, Act::Cast, target))
}

/// : an item the target menu's grenade list takes: with the area's RestrictMode
/// clear, ItemType 6 (a grenade), or ItemType 0x31 with an ItemType 0x30 item (a launcher) in
/// slot 0x100 or 0x80.
pub fn grenade(itemtype: i32, restricted: bool, launcher: bool) -> bool {
    !restricted && (itemtype == 6 || (itemtype == 0x31 && launcher))
}

/// / trap kits (ItemType 0x1c, not plot): those whose first active
/// property's subtype is one of these can be set on a door or a placeable.
pub const SETTABLE_MINES: [u16; 15] = [3, 4, 5, 6, 7, 8, 0xe, 0xf, 0x10, 0x13, 0x14, 0x15, 0x16, 0x19, 0x1a];

/// One party item as the item builders read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemIn {
    /// the server id.
    pub id: u32,
    /// CSWSItem::GetIcon.
    pub icon: String,
    /// The base item's ItemType.
    pub itemtype: i32,
    /// : Plot.
    pub plot: bool,
    pub stack: i32,
    pub charges: i32,
    /// The first active property's subtype (GetActiveProperty(0) +2).
    pub first_subtype: Option<u16>,
    pub security: bool,
    /// The CastSpell (10) property's spell's ItemTargeting.
    pub cast_targeting: Option<u8>,
}

pub fn grenade_list(items: &[ItemIn], restricted: bool, launcher: bool, target: u32) -> Vec<Entry> {
    items
        .iter()
        .filter(|i| grenade(i.itemtype, restricted, launcher))
        .map(|i| Entry { count: i.stack, ..Entry::with(i.id | ITEM_ENTRY, &i.icon, Act::Throw, target) })
        .collect()
}

pub fn security_items(items: &[ItemIn], target: u32) -> Vec<Entry> {
    items
        .iter()
        .filter(|i| i.itemtype == 0x1b && i.security)
        .map(|i| Entry { count: i.charges.max(i.stack), ..Entry::with(i.id | ITEM_ENTRY, &i.icon, Act::SecurityItem, target) })
        .collect()
}

/// / : with the area's RestrictMode clear and Demolitions usable, the
/// party's trap kits (ItemType 0x1c, not plot) whose first property's subtype is settable
/// on the target.
pub fn mine_list(items: &[ItemIn], restricted: bool, demolitions: bool, target: u32) -> Vec<Entry> {
    if restricted || !demolitions {
        return Vec::new();
    }
    items
        .iter()
        .filter(|i| !i.plot && i.itemtype == 0x1c && i.first_subtype.is_some_and(|s| SETTABLE_MINES.contains(&s)))
        .map(|i| Entry::with(i.id | ITEM_ENTRY, &i.icon, Act::SetMine, target))
        .collect()
}

/// What the player brings to the door and placeable builders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayerIn {
    /// The area's RestrictMode.
    pub restricted: bool,
    /// CSWCCreatureStats::GetCanUseSkill(6) (Security) and (1) (Demolitions).
    pub security: bool,
    pub demolitions: bool,
    /// lightsaber test of the right hand's item (slot 0x10): its set, or
    /// its ItemType 0x27, 0x28 or 0x29.
    pub saber: bool,
}

/// The client door's fields reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DoorIn {
    /// Showing 0x2742 or 0x2743 (opened1/opened2).
    pub open: bool,
    pub is_static: bool,
    pub locked: bool,
    pub plot: bool,
    pub flag_108: bool,
    /// The server door; None without one.
    pub key_required: Option<bool>,
}

pub fn door_list(list: usize, d: &DoorIn, p: &PlayerIn, items: &[ItemIn], security_icon: &str, target: u32) -> Vec<Entry> {
    let mut out = Vec::new();
    match list {
        0 => {
            if d.open || d.is_static {
                return out;
            }
            let mut saber = false;
            if d.locked && !d.plot && p.saber {
                out.push(Entry::with(DOOR_SABER, "i_doorsaber", Act::DoorSaber, target));
                saber = true;
            }
            if !d.plot && !p.restricted && d.locked && !saber {
                out.push(Entry::with(BASH, "i_attack", Act::Bash, target));
            }
        }
        1 => {
            if d.locked && d.key_required == Some(false) && p.security {
                out.push(Entry::with(SECURITY, security_icon, Act::Security, target));
                out.extend(security_items(items, target));
            }
        }
        2 => {
            if d.locked && !d.flag_108 {
                out.extend(mine_list(items, p.restricted, p.demolitions, target));
            }
        }
        _ => {}
    }
    out
}

/// The client placeable's fields reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlaceableIn {
    /// The server placeable's (an inventory); None without a server placeable.
    pub inventory: Option<bool>,
    pub plot: bool,
    pub locked: bool,
}

pub fn placeable_list(list: usize, pl: &PlaceableIn, p: &PlayerIn, items: &[ItemIn], security_icon: &str, target: u32) -> Vec<Entry> {
    let mut out = Vec::new();
    match list {
        0 => {
            if !pl.plot && !p.restricted && pl.locked {
                out.push(Entry::with(BASH, "i_attack", Act::Bash, target));
            }
        }
        1 => {
            if pl.inventory == Some(true) && pl.locked && p.security {
                out.push(Entry::with(SECURITY, security_icon, Act::Security, target));
                // : the security items, then its second loop over the plot items.
                out.extend(security_items(items, target));
                let plot: Vec<Entry> = items
                    .iter()
                    .filter(|i| i.plot && i.cast_targeting == Some(2))
                    .map(|i| Entry { count: i.charges.max(i.stack), ..Entry::with(i.id | ITEM_ENTRY, &i.icon, Act::PlotItem, target) })
                    .collect();
                if !plot.is_empty() {
                    // Its index restarts at 0 and SetSize(k + 1) precedes each write of entry
                    // k: the list ends as long as the plot items (the flags each slot had stay:
                    // the constructor's 1 either way).
                    out = plot;
                }
            }
        }
        2 => {
            if pl.locked {
                out.extend(mine_list(items, p.restricted, p.demolitions, target));
            }
        }
        _ => {}
    }
    out
}

pub fn trigger_list(list: usize, demolitions: bool, hostile: bool, target: u32) -> Vec<Entry> {
    match list {
        0 if demolitions && hostile => vec![Entry::with(DISABLE_MINE, "i_disablemine", Act::DisableMine, target)],
        1 if demolitions => vec![Entry::with(RECOVER_MINE, "i_recovermine", Act::RecoverMine, target)],
        _ => Vec::new(),
    }
}

/// slot choice for list `i`: the entry whose id is the remembered one for the
/// menu's kind, else the first; drawn usable when its bit 0 is
/// set and PopulateMenus' local_10 (`disabled`) is clear.
pub fn remembered_row(kind: i8) -> Option<usize> {
    // A kind of -1 reads - 0xc (the lists' own words): no row of the table; nothing
    // matches an id there in practice, so the first entry shows.
    (0..4).contains(&kind).then_some(kind as usize)
}

/// One equipped item as reads it (a droid player character's slots, `this` + 0x228 +
/// n x 4, n < 15).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DroidItem {
    /// The item's id.
    pub id: u32,
    /// CSWCItem, the item's own icon.
    pub icon: String,
    /// The spell its first property names (the property is type 10, its
    /// subtype), None when it has none or the table has no such spell.
    pub spell: Option<crate::action_lists::Power>,
    /// The server item's active property 0: its cost value (+6), when the server item and the
    /// property exist.
    pub active_cost_value: Option<u16>,
    /// : the uses the property has left.
    pub uses: u16,
}

pub fn droid_list(slots: &[DroidItem], list: i32, exclusion_mask: u32, item_types: u32, target: u32) -> Vec<Entry> {
    struct Kept {
        group: i16,
        rank: i16,
        item: usize,
    }
    let mut kept: Vec<Kept> = Vec::new();
    for (at, it) in slots.iter().take(15).enumerate() {
        let Some(spell) = &it.spell else { continue };
        if spell.exclusion & exclusion_mask != 0 {
            continue;
        }
        for &raw in &spell.categories {
            let v = raw as i16 as i32;
            let rank = (v % 10) as i16;
            let tens = v / 10;
            let l = tens / 100;
            let group = (tens - (l as i16 as i32) * 100) as i16;
            if l != list {
                continue;
            }
            let mut found = false;
            let mut i = 0;
            while i < kept.len() && !found {
                if kept[i].group == group {
                    found = true;
                    if kept[i].rank < rank {
                        kept[i].rank = rank;
                        kept[i].item = at;
                    }
                } else if group < kept[i].group {
                    found = true;
                    kept.insert(i, Kept { group, rank, item: at });
                }
                i += 1;
            }
            if !found {
                kept.push(Kept { group, rank, item: at });
            }
        }
    }
    kept.iter()
        .map(|k| {
            let it = &slots[k.item];
            let spell = it.spell.as_ref().expect("kept items have a spell");
            let icon = if spell.icon.is_empty() { &it.icon } else { &spell.icon };
            let mut e = Entry::with(it.id | SPELL_ENTRY, icon, Act::HostileCast, target);
            e.name = if spell.name >= 0 { crate::action_lists::Name::Strref(spell.name as u32) } else { crate::action_lists::Name::None };
            let mut usable = true;
            if it.active_cost_value.is_some_and(|c| it.uses == 0 && c != 0xd && c != 7) {
                usable = false;
                e.flags = (e.flags & 0xffff_ffe1) | 2;
            }
            if spell.forbid & item_types != 0 {
                usable = false;
                e.flags = (e.flags & 0xffff_ffe1) | 4;
            }
            if spell.require & item_types != spell.require {
                usable = false;
                e.flags = (e.flags & 0xffff_ffe1) | 6;
            }
            e.flags = (e.flags & !1) | u32::from(usable);
            e
        })
        .collect()
}

pub const STR_ATTACK: u32 = 0x177;
pub const STR_BASH: u32 = 0x170;
pub const STR_SECURITY: u32 = 0x149;
pub const STR_DISABLE_MINE: u32 = 0x172;
pub const STR_RECOVER_MINE: u32 = 0x5fb;
pub const STR_DOOR_SABER: u32 = 0xbc50;

/// Names the target menu's own entries (the ones a list builder makes with a GUI string) and the
/// grenades/mines/security items (the item's own name).
pub fn name_menu_entries(list: &mut [Entry]) {
    use crate::action_lists::Name;
    for e in list {
        if e.name != Name::None {
            continue;
        }
        e.name = match (e.act, e.id) {
            (Act::Attack, ATTACK) => Name::Strref(STR_ATTACK),
            (Act::Bash, BASH) => Name::Strref(STR_BASH),
            (Act::Security, SECURITY) => Name::Strref(STR_SECURITY),
            (Act::DisableMine, DISABLE_MINE) => Name::Strref(STR_DISABLE_MINE),
            (Act::RecoverMine, RECOVER_MINE) => Name::Strref(STR_RECOVER_MINE),
            (Act::DoorSaber, DOOR_SABER) => Name::Strref(STR_DOOR_SABER),
            (Act::Throw | Act::SetMine | Act::SecurityItem | Act::PlotItem, _) => Name::Plain,
            _ => Name::None,
        };
    }
}

/// names for the attack list's feat entries (`own`: the target is the player
/// character), then the rest through [`name_menu_entries`].
pub fn name_attack_list(list: &mut [Entry], strref: &dyn Fn(u16) -> Option<u32>, own: bool) {
    use crate::action_lists::Name;
    for e in list.iter_mut() {
        if e.act == Act::FeatAttack
            && let Some(s) = strref((e.id & 0xffff) as u16)
        {
            e.name = Name::Feat { strref: s, own };
        }
    }
    name_menu_entries(list);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// and over every kind: the category picks the builder, the kind the
    /// remembered row.
    #[test]
    fn categories_and_kinds() {
        let hostile = Kind::Creature { hostile: true };
        let friendly = Kind::Creature { hostile: false };
        assert_eq!([hostile, friendly, Kind::Door, Kind::Placeable { inventory: true }, Kind::Placeable { inventory: false }, Kind::Trigger, Kind::Other].map(|k| category(k, false)), [4, 3, 1, 1, 3, 2, 0]);
        assert_eq!(category(friendly, true), 4);
        assert_eq!([hostile, friendly, Kind::Door, Kind::Placeable { inventory: true }, Kind::Placeable { inventory: false }, Kind::Trigger].map(|k| menu_kind(Some(k), false)), [3, 2, 0, 0, 2, 1]);
        assert_eq!(menu_kind(None, false), -1);
        assert_eq!(remembered_row(-1), None);
        assert_eq!(remembered_row(3), Some(3));
    }

    /// + : the melee chains' best feat each (Master Flurry 0x35 over
    /// Flurry 0xb; Improved Power Attack 0x11 over Power Attack 0x1c), then Attack; a ranged
    /// weapon takes the blaster chains; a restricted area gives nothing.
    #[test]
    fn the_attack_list() {
        let feats = [0xbu16, 0x35, 0x1c, 0x11, 0x1d, 0x12];
        let has = |f: u16| feats.contains(&f);
        let icon = |f: u16| Some(format!("ip_{f:x}"));
        let got: Vec<(u32, String, Act)> = attack_list(false, false, &has, &icon, 0x55).into_iter().map(|e| (e.id, e.icon, e.act)).collect();
        assert_eq!(got, vec![(0x35 | FEAT_ENTRY, "ip_35".into(), Act::FeatAttack), (0x11 | FEAT_ENTRY, "ip_11".into(), Act::FeatAttack), (ATTACK, "i_attack".into(), Act::Attack)]);
        let ranged: Vec<u32> = attack_list(true, false, &has, &icon, 0x55).into_iter().map(|e| e.id).collect();
        assert_eq!(ranged, vec![0x12 | FEAT_ENTRY, ATTACK]);
        assert!(attack_list(false, true, &has, &icon, 0x55).is_empty());
        // A feat CSWRules::GetFeat doesn't know adds nothing.
        assert_eq!(attack_list(false, false, &has, &|_| None, 1).len(), 1);
        assert_eq!(best_feat([0xdc, -1, -1], &|f| f == 0xffff), -1);
    }

    #[test]
    fn hostile_powers_inputs() {
        assert_eq!(hostile_exclusion(None), (4, false));
        assert_eq!(hostile_exclusion(Some((5, 2))), (2, false));
        assert_eq!(hostile_exclusion(Some((6, 2))), (1, true));
        assert_eq!(hostile_exclusion(Some((6, 0))), (1, false));
        assert_eq!(hostile_exclusion(Some((3, 2))), (0, false));
        let icon = |f: u16| Some(format!("ip_{f:x}"));
        let both = |f: u16| f == 0xea || f == 0xeb;
        assert_eq!(droid_entry(&both, 0, &icon, 9).map(|e| (e.id, e.icon)), Some((0x10d | SPELL_ENTRY, "ip_eb".into())));
        assert_eq!(droid_entry(&both, 1, &icon, 9).map(|e| e.id), Some(0xc9 | SPELL_ENTRY));
        assert_eq!(droid_entry(&|f| f == 0xeb, 1, &icon, 9), None);
        assert_eq!(droid_entry(&|_| false, 0, &icon, 9), None);
    }

    fn item(id: u32, itemtype: i32) -> ItemIn {
        ItemIn { id, icon: format!("i{id}"), itemtype, stack: 3, charges: 5, ..Default::default() }
    }

    /// The item lists: grenades (ItemType 6, or 0x31 with a launcher), the security items (0x1b
    /// with property 0x25, the larger of charges and stack), the settable mines (0x1c, not plot
    /// the subtype in the game's switch).
    #[test]
    fn the_item_lists() {
        let mut spike = item(4, 0x1b);
        spike.security = true;
        let mut mine = item(5, 0x1c);
        mine.first_subtype = Some(0x13);
        let mut odd_mine = item(6, 0x1c);
        odd_mine.first_subtype = Some(9);
        let items = [item(1, 6), item(2, 0x31), item(3, 0x1a), spike, mine, odd_mine];
        assert_eq!(grenade_list(&items, false, false, 7).iter().map(|e| (e.id, e.count)).collect::<Vec<_>>(), vec![(1 | ITEM_ENTRY, 3)]);
        assert_eq!(grenade_list(&items, false, true, 7).len(), 2);
        assert!(grenade_list(&items, true, true, 7).is_empty());
        assert_eq!(security_items(&items, 7).iter().map(|e| (e.id, e.count)).collect::<Vec<_>>(), vec![(4 | ITEM_ENTRY, 5)]);
        assert_eq!(mine_list(&items, false, true, 7).iter().map(|e| e.id).collect::<Vec<_>>(), vec![5 | ITEM_ENTRY]);
        assert!(mine_list(&items, false, false, 7).is_empty());
    }

    /// : a locked door gives the saber with a lightsaber in hand, else Bash; Security
    /// only when no key is required; an open door nothing.
    #[test]
    fn a_doors_lists() {
        let locked = DoorIn { locked: true, key_required: Some(false), ..Default::default() };
        let p = PlayerIn { security: true, demolitions: true, ..Default::default() };
        let ids = |l: Vec<Entry>| l.iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(ids(door_list(0, &locked, &p, &[], "isk_security", 3)), vec![BASH]);
        assert_eq!(ids(door_list(0, &locked, &PlayerIn { saber: true, ..p }, &[], "", 3)), vec![DOOR_SABER]);
        assert_eq!(ids(door_list(0, &DoorIn { open: true, ..locked }, &p, &[], "", 3)), Vec::<u32>::new());
        assert_eq!(ids(door_list(0, &DoorIn { plot: true, ..locked }, &PlayerIn { saber: true, ..p }, &[], "", 3)), Vec::<u32>::new());
        let sec = door_list(1, &locked, &p, &[], "isk_security", 3);
        assert_eq!((sec[0].id, sec[0].icon.as_str(), sec[0].act), (SECURITY, "isk_security", Act::Security));
        assert!(door_list(1, &DoorIn { key_required: Some(true), ..locked }, &p, &[], "", 3).is_empty());
        assert!(door_list(0, &DoorIn::default(), &p, &[], "", 3).is_empty());
    }

    /// : Bash on a locked placeable; a container's Security list replaced by the
    /// plot items with ItemTargeting 2.
    #[test]
    fn a_placeables_lists() {
        let chest = PlaceableIn { inventory: Some(true), locked: true, plot: false };
        let p = PlayerIn { security: true, ..Default::default() };
        assert_eq!(placeable_list(0, &chest, &p, &[], "", 1).iter().map(|e| e.id).collect::<Vec<_>>(), vec![BASH]);
        assert!(placeable_list(0, &PlaceableIn { locked: false, ..chest }, &p, &[], "", 1).is_empty());
        assert_eq!(placeable_list(1, &chest, &p, &[], "isk_security", 1).len(), 1);
        let mut key = item(9, 0x2d);
        key.plot = true;
        key.cast_targeting = Some(2);
        let got = placeable_list(1, &chest, &p, &[key], "isk_security", 1);
        assert_eq!(got.iter().map(|e| (e.id, e.act)).collect::<Vec<_>>(), vec![(9 | ITEM_ENTRY, Act::PlotItem)]);
        assert_eq!(trigger_list(0, true, false, 1).len(), 0);
        assert_eq!(trigger_list(0, true, true, 1)[0].id, DISABLE_MINE);
        assert_eq!(trigger_list(1, true, false, 1)[0].icon, "i_recovermine");
    }

    /// : a droid's devices grouped like the powers (the best rank of a group, groups
    /// in order), left out by the target's exclusions, named by the spell, iconed by the spell
    /// or else the item, greyed for no uses (unless cost value 0xd or 7), a forbidden or a
    /// missing item type.
    #[test]
    fn a_droids_hostile_list() {
        use crate::action_lists::{Name, Power};
        let spell = |id: u32, group: i32, rank: i32, icon: &str| Power { id, icon: icon.into(), categories: vec![1000 + group * 10 + rank], name: id as i32 + 100, ..Default::default() };
        let item = |id: u32, spell: Option<Power>| DroidItem { id, icon: format!("ii_{id}"), spell, active_cost_value: None, uses: 5 };
        let slots = vec![
            item(0x50, Some(spell(1, 4, 0, "ip_a"))),
            item(0x51, Some(spell(2, 4, 2, "ip_b"))),
            item(0x52, Some(spell(3, 1, 1, ""))),
            item(0x53, None),
            item(0x54, Some(Power { categories: vec![3000], ..spell(4, 0, 0, "ip_friendly") })),
        ];
        let got = droid_list(&slots, 1, 0, 0, 0x99);
        let shown: Vec<(u32, &str, Name, Act, u32, u32)> = got.iter().map(|e| (e.id, e.icon.as_str(), e.name, e.act, e.target, e.flags)).collect();
        assert_eq!(shown, vec![(0x52 | SPELL_ENTRY, "ii_82", Name::Strref(103), Act::HostileCast, 0x99, 1), (0x51 | SPELL_ENTRY, "ip_b", Name::Strref(102), Act::HostileCast, 0x99, 1)]);
        // The target's exclusions: spell 2 excludes bit 2, a droid target's mask.
        let mut s2 = slots.clone();
        s2[1].spell.as_mut().unwrap().exclusion = 2;
        assert_eq!(droid_list(&s2, 1, 2, 0, 0).iter().map(|e| e.id & 0xff).collect::<Vec<_>>(), vec![0x52, 0x50]);
        // No uses left: greyed with reason 1, except for cost values 0xd and 7.
        let mut s3 = slots.clone();
        s3[2].uses = 0;
        s3[2].active_cost_value = Some(3);
        assert_eq!(droid_list(&s3, 1, 0, 0, 0)[0].flags, 2);
        s3[2].active_cost_value = Some(0xd);
        assert_eq!(droid_list(&s3, 1, 0, 0, 0)[0].flags, 1);
        s3[2].active_cost_value = Some(7);
        assert_eq!(droid_list(&s3, 1, 0, 0, 0)[0].flags, 1);
        s3[2].active_cost_value = None;
        assert_eq!(droid_list(&s3, 1, 0, 0, 0)[0].flags, 1);
        // Forbidden and required item types; the later reason replaces the earlier.
        let mut s4 = slots.clone();
        s4[2].spell.as_mut().unwrap().forbid = 0x20;
        assert_eq!(droid_list(&s4, 1, 0, 0x20, 0)[0].flags, 4);
        s4[2].spell.as_mut().unwrap().forbid = 0;
        s4[2].spell.as_mut().unwrap().require = 0x41;
        assert_eq!(droid_list(&s4, 1, 0, 0x40, 0)[0].flags, 6);
        assert_eq!(droid_list(&s4, 1, 0, 0x41, 0)[0].flags, 1);
        // The slots past the fifteenth aren't read.
        let many: Vec<DroidItem> = (0..16).map(|i| item(i, (i == 15).then(|| spell(9, 7, 0, "x")))).collect();
        assert!(droid_list(&many, 1, 0, 0, 0).is_empty());
    }

    /// The menu's own entries carry the GUI strings the builders name them with; feats the feat's
    /// name (own: the self label), grenades their items'.
    #[test]
    fn the_menu_entries_are_named() {
        use crate::action_lists::Name;
        let mut l = attack_list(false, false, &|f| f == 8, &|f| Some(format!("if_{f}")), 7);
        name_attack_list(&mut l, &|f| (f == 8).then_some(0x1234), true);
        assert_eq!(l[0].name, Name::Feat { strref: 0x1234, own: true });
        assert_eq!(l[1].name, Name::Strref(0x177));
        let mut d = door_list(0, &DoorIn { locked: true, ..Default::default() }, &PlayerIn::default(), &[], "", 3);
        name_menu_entries(&mut d);
        assert_eq!(d[0].name, Name::Strref(0x170));
        let mut g = grenade_list(&[ItemIn { id: 5, itemtype: 6, stack: 2, ..Default::default() }], false, false, 3);
        name_menu_entries(&mut g);
        assert_eq!((g[0].name, g[0].count), (Name::Plain, 2));
        let mut dis = trigger_list(0, true, true, 3);
        name_menu_entries(&mut dis);
        assert_eq!(dis[0].name, Name::Strref(STR_DISABLE_MINE));
        let mut rec = trigger_list(1, true, true, 3);
        name_menu_entries(&mut rec);
        assert_eq!(rec[0].name, Name::Strref(STR_RECOVER_MINE));
    }
}
