//! The HUD menus' entry builders as the engine writes them: the 0x3c-byte entries of the action bar's
//! and the target menu's lists (CExoArrayList, +0 the block, +4 the count, +8 the capacity), each
//! written by the game's own steps through [`BuildHost`], whose methods are the calls the engine makes
//! . target_lists.rs and action_lists.rs are the rules the
//! viewer used before; redemption builders now run these over tsl-sim (hud_builders_sim.rs) and
//! read the names, icons and flags off the entries ([`ExeEntry::to_entry`]).

use tsl_formats::exo::{Arg, ExoResRef, ExoString};

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;
/// The entry's size.
pub const ENTRY_SIZE: usize = 0x3c;

/// The callbacks the builders put.
pub mod callback {
    /// : a feat attack.
    pub const FEAT_ATTACK: u32 = 0x0077_b0c0;
    /// : a power (or a feat's spell) cast.
    pub const CAST: u32 = 0x0077_91a0;
    pub const HOSTILE_CAST: u32 = 0x0077_94e0;
    /// : the medical choice.
    pub const MEDICAL: u32 = 0x0077_c780;
    /// : an item used on the object.
    pub const USE_ITEM: u32 = 0x0077_cc80;
    /// : a grenade thrown.
    pub const THROW: u32 = 0x0077_cd00;
    /// : the plain attack.
    pub const ATTACK: u32 = 0x0077_ce00;
}

/// The GUI string and CreateUsableItemEntry put in parentheses ("self" / "equipped":
/// 0x9475).
pub const STR_OWN: u32 = 0x9475;
pub const DROID_CONFUSION: &[u8] = b"000_Droid_Conf_Active";

/// One 0x3c-byte entry, field by field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExeEntry {
    /// +0 (and +4, the block's size).
    pub name: ExoString,
    /// +8.
    pub id: u32,
    pub callback: [u32; 4],
    pub object: u32,
    pub icon: ExoResRef,
    pub flags: u32,
    pub count: i32,
    pub byte_38: u8,
}

impl ExeEntry {
    /// The bits no code here writes (the allocator's leftovers in a new block).
    pub const LEFTOVER: u32 = !0x1f;

    /// (CExoString, CResRef, then ) on a new element whose
    /// held `leftover` (its bits 5-31 stay).
    pub fn constructed(leftover: u32) -> ExeEntry {
        let mut name = ExoString::new();
        name.assign_cstr(Some(b""));
        let mut icon = ExoResRef::new();
        icon.assign_cstr(Some(b""));
        ExeEntry { name, id: u32::MAX, callback: [0, 0, 0, u32::MAX], object: INVALID, icon, flags: (leftover | 1) & 0xffff_ffe1, count: 1, byte_38: 0 }
    }

    pub fn assign(&mut self, other: &ExeEntry) {
        self.name.assign(&other.name);
        self.id = other.id;
        self.callback = other.callback;
        self.object = other.object;
        self.icon.assign_raw16(&other.icon.0);
        self.flags = (self.flags & 0xffff_fffe) | (other.flags & 1);
        self.flags = (self.flags & 0xffff_ffe1) | (((other.flags >> 1) & 0xf) << 1);
        self.count = other.count;
        self.byte_38 = other.byte_38;
    }

    /// bits 5-31 (the allocator's).
    pub fn leftover(&self) -> u32 {
        self.flags & Self::LEFTOVER
    }

    /// The entry as the viewer's menus read it (action_lists.rs `Entry`): the id, the icon's text,
    /// the flags, the callback named, the object, the stack and the name's text.
    pub fn to_entry(&self) -> crate::action_lists::Entry {
        let end = self.icon.0.iter().position(|&b| b == 0).unwrap_or(16);
        crate::action_lists::Entry {
            id: self.id,
            icon: String::from_utf8_lossy(&self.icon.0[..end]).into_owned(),
            flags: self.flags & 0x1f,
            act: act_of(self.callback[0], self.id),
            target: self.object,
            count: self.count,
            name: crate::action_lists::Name::None,
            text: Some(String::from_utf8_lossy(self.name.text()).into_owned()),
        }
    }
}

/// The callback as the viewer's `Act` (`id` tells the medical choice's kind apart from the
/// rest of CreateUsableItemEntry's).
pub fn act_of(code: u32, _id: u32) -> crate::action_lists::Act {
    use crate::action_lists::Act;
    match code {
        callback::FEAT_ATTACK => Act::FeatAttack,
        callback::CAST => Act::Cast,
        callback::HOSTILE_CAST => Act::HostileCast,
        callback::MEDICAL => Act::Medical,
        callback::USE_ITEM => Act::UseItem,
        callback::THROW => Act::Throw,
        callback::ATTACK => Act::Attack,
        _ => Act::None,
    }
}

/// A CExoArrayList of entries: the block (its length the capacity, +8), and the count (+4).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntryList {
    /// The block: `capacity` elements (empty: the null pointer).
    pub data: Vec<ExeEntry>,
    /// +4.
    pub count: i32,
    /// +8.
    pub capacity: i32,
}

impl EntryList {
    /// The entries in use.
    pub fn entries(&self) -> &[ExeEntry] {
        &self.data[..(self.count.max(0) as usize).min(self.data.len())]
    }

    pub fn set_size(&mut self, n: i32, leftover: &mut dyn FnMut() -> u32) {
        if n == 0 {
            if !self.data.is_empty() {
                self.data = Vec::new();
                self.capacity = 0;
            }
        } else {
            self.capacity = n;
            let mut fresh: Vec<ExeEntry> = (0..n.max(0)).map(|_| ExeEntry::constructed(leftover())).collect();
            let copy = (self.count.max(0) as usize).min(fresh.len()).min(self.data.len());
            for (new, old) in fresh.iter_mut().zip(&self.data).take(copy) {
                new.assign(old);
            }
            self.data = fresh;
        }
        self.count = n;
    }

    /// SetSize(count + 1) as the builders call it (the new element's leftovers 0), answering the new
    /// entry's index (the count before).
    fn grow(&mut self) -> usize {
        let at = self.count;
        self.set_size(at.wrapping_add(1), &mut || 0);
        at as usize
    }
}

/// What the builders ask of the game, one method per call they make (the reads of fields are the
/// methods without `&mut self`). Objects are the host's handles (0: none).
pub trait BuildHost {
    // ---- fields read
    /// An object's +4 (its id).
    fn id_of(&self, object: u32) -> u32;
    /// The client creature's stats.
    fn client_stats(&self, creature: u32) -> u32;
    /// The server creature's stats.
    fn server_stats(&self, server: u32) -> u32;
    /// The server area's RestrictMode.
    fn restrict_mode(&self, area: u32) -> u32;
    /// A client item's base item.
    fn client_item_base(&self, item: u32) -> u32;
    fn base_ranged(&self, base: u32) -> u8;
    fn base_item_type(&self, base: u32) -> u8;
    /// A feat's (CSWFeat) name strref (+8) and icon.
    fn feat_strref(&self, feat: u32) -> u32;
    fn feat_icon(&self, feat: u32) -> [u8; 16];
    fn item_id(&self, item: u32) -> u32;
    fn item_stack(&self, item: u32) -> i32;
    fn property_byte(&self, property: u32) -> u8;

    // ---- calls
    /// CSWCCreature::GetServerCreature.
    fn server_creature(&mut self, creature: u32) -> u32;
    /// CSWSCreatureStats::HasFeat on the server stats.
    fn has_feat(&mut self, stats: u32, feat: u16) -> bool;
    /// on the client stats.
    fn client_has_feat(&mut self, stats: u32, feat: u16) -> bool;
    /// CSWRules::GetFeat: 0 for none.
    fn get_feat(&mut self, feat: u16) -> u32;
    /// CClientExoApp::GetGUIString.
    fn gui_string(&mut self, strref: u32) -> ExoString;
    /// on a feat: its name (+8) through CTlkTable::Fetch.
    fn feat_name(&mut self, feat: u32) -> ExoString;
    fn global_number(&mut self, name: &[u8]) -> i8;
    /// CSWSObject::GetArea on the server creature.
    fn area(&mut self, server: u32) -> u32;
    /// CSWCCreature::GetEquippedItemID.
    fn equipped_item_id(&mut self, creature: u32, slot: u32) -> u32;
    /// : the client object by id.
    fn client_object(&mut self, id: u32) -> u32;
    /// A client object's dispatch table (its item cast).
    fn as_item(&mut self, object: u32) -> u32;
    fn base_item(&mut self, base: u32) -> u32;
    fn usable_filter(&mut self, creature: u32, item: u32, equipped: u32, kind: u8) -> bool;
    fn grenade_filter(&mut self, creature: u32, item: u32) -> bool;
    /// The client app's : the player's language.
    fn player_language(&mut self) -> u32;
    fn item_name(&mut self, item: u32, language: u32, out: &mut ExoString);
    /// CSWSItem::GetIcon: the 16 bytes it answers.
    fn item_icon(&mut self, item: u32) -> [u8; 16];
    /// CSWItem::GetBaseItem on the server item.
    fn item_base(&mut self, item: u32) -> u32;
    /// on the item: whether it found one, and the local after.
    fn item_property(&mut self, item: u32, kind: u16, subtype: u16) -> (bool, u32);
    /// CClientExoApp::GetSWParty then CSWParty::GetPlayerCharacter.
    fn player_character(&mut self) -> u32;
    fn set_parse_object(&mut self, object: u32);
    /// CSWTlkTable::GetObjectGender (0x7feec0).
    fn object_gender(&mut self) -> u8;
    fn set_parse_gender(&mut self, gender: u8);
    fn set_parse_flag(&mut self);
    /// CTlkTable::ParseStr.
    fn parse_str(&mut self, text: &mut ExoString);
}

/// : `c` when `special` is one of the three, else 0.
pub fn pick(special: i32, a: i32, b: i32, c: i32) -> i32 {
    if special == a || special == b || special == c { c } else { 0 }
}

/// on the client creature: the first of the three feats it has (HasFeat on
/// the server stats when the server creature has them, on the client stats when it
/// has none or there is no server creature; each asked by its low 16 bits), -1 for none.
pub fn best_feat(h: &mut impl BuildHost, creature: u32, a: u32, b: u32, c: u32) -> u32 {
    let server = h.server_creature(creature);
    if server != 0 && h.server_stats(server) != 0 {
        for f in [a, b, c] {
            let stats = h.server_stats(server);
            if h.has_feat(stats, f as u16) {
                return f;
            }
        }
    } else {
        for f in [a, b, c] {
            let stats = h.client_stats(creature);
            if h.client_has_feat(stats, f as u16) {
                return f;
            }
        }
    }
    u32::MAX
}

/// on the client creature: for a feat other than -1
/// GetFeat, a new entry (SetSize), the feat's name by GetGUIString of its +8 (and when the target
/// is the creature itself, + " (" + GUI 0x9475 + ")"), the callback's four words, the target's
/// id, the id feat | 0x10000000, the feat's icon.
pub fn feat_entry(h: &mut impl BuildHost, creature: u32, feat: u32, list: &mut EntryList, callback: [u32; 4], target: u32) {
    if feat == u32::MAX {
        return;
    }
    let f = h.get_feat(feat as u16);
    let at = list.grow();
    if f == 0 {
        return;
    }
    let mut name = h.gui_string(h.feat_strref(f));
    if target == creature {
        let close = ExoString::from_cstr(Some(b")"));
        let open = ExoString::from_cstr(Some(b" ("));
        let label = h.gui_string(STR_OWN);
        let joined = name.concat(&open).concat(&label).concat(&close);
        name.assign(&joined);
    }
    let e = &mut list.data[at];
    e.name.assign(&name);
    e.callback = callback;
    e.object = h.id_of(target);
    e.id = feat | 0x1000_0000;
    e.icon.assign_raw16(&h.feat_icon(f));
}

/// feat chains, each three: with a ranged weapon in the right hand
/// Power Blast, Rapid Shot and Sniper Shot's; else Critical Strike, Flurry, Power Attack's and
/// feat 0xdc alone.
pub const RANGED_CHAINS: [[u32; 3]; 3] = [[0x52, 0x12, 0x1d], [0x1a, 0x5c, 0x1e], [0x4d, 0x14, 0x1f]];
pub const MELEE_CHAINS: [[u32; 3]; 4] = [[0x51, 0x13, 8], [0x35, 0x5b, 0xb], [0x53, 0x11, 0x1c], [0xdc, u32::MAX, u32::MAX]];

pub fn attack_feats(h: &mut impl BuildHost, creature: u32, list: &mut EntryList, target: u32) {
    let server = h.server_creature(creature);
    if server == 0 {
        return;
    }
    let area = h.area(server);
    if h.restrict_mode(area) != 0 {
        return;
    }
    let id = h.equipped_item_id(creature, 0x10);
    let mut ranged = false;
    if id != INVALID {
        let object = h.client_object(id);
        if object != 0 && h.as_item(object) != 0 {
            let item = h.as_item(object);
            let base = h.base_item(h.client_item_base(item));
            if base != 0 && h.base_ranged(base) > 0 {
                ranged = true;
            }
        }
    }
    let chains: &[[u32; 3]] = if ranged { &RANGED_CHAINS } else { &MELEE_CHAINS };
    for c in chains {
        let feat = best_feat(h, creature, c[0], c[1], c[2]);
        feat_entry(h, creature, feat, list, [callback::FEAT_ATTACK, 0, 0, 0], target);
    }
}

pub fn droid_entry(h: &mut impl BuildHost, creature: u32, list: &mut EntryList, target: u32) {
    let conf = h.global_number(DROID_CONFUSION);
    let mut spell = 0u32;
    let mut feat = 0u32;
    let stats = h.client_stats(creature);
    if h.client_has_feat(stats, 0xeb) && conf == 0 {
        spell = 0x10d;
        feat = h.get_feat(0xeb);
    } else {
        let stats = h.client_stats(creature);
        if h.client_has_feat(stats, 0xea) {
            spell = 0xc9;
            feat = h.get_feat(0xea);
        }
    }
    if spell == 0 || feat == 0 {
        return;
    }
    let at = list.grow();
    let name = h.feat_name(feat);
    let e = &mut list.data[at];
    e.name.assign(&name);
    e.callback = [callback::CAST, 0, 0, 0];
    e.object = h.id_of(target);
    e.id = spell | 0x2000_0000;
    e.icon.assign_raw16(&h.feat_icon(feat));
    e.flags &= 0xffff_ffe1;
    e.flags |= 1;
}

/// The item's name as the three item builders read it: CExoString, the player's language
/// CExoLocString::GetString on.
fn item_text(h: &mut impl BuildHost, item: u32) -> ExoString {
    let mut s = ExoString::new();
    let language = h.player_language();
    h.item_name(item, language, &mut s);
    s
}

/// CExoString::Format(s, fmt, s.CStr, ...): the string formatted with its own text first.
fn format_self(s: &mut ExoString, fmt: &[u8], rest: &[Arg]) {
    let own = s.cstr().to_vec();
    let mut args = vec![Arg::Str(Some(&own))];
    args.extend_from_slice(rest);
    let _ = s.format(fmt, &args);
}

pub fn usable_item_entry(h: &mut impl BuildHost, creature: u32, list: &mut EntryList, item: u32, equipped: u32, kind: u8) {
    let at = list.count;
    if !h.usable_filter(creature, item, equipped, kind) {
        return;
    }
    let mut name = item_text(h, item);
    let stack = h.item_stack(item);
    if stack > 1 {
        if equipped != 0 {
            let label = h.gui_string(STR_OWN);
            let l = label.cstr().to_vec();
            format_self(&mut name, b"%s (%s) (%d)", &[Arg::Str(Some(&l)), Arg::Int(stack)]);
        } else {
            format_self(&mut name, b"%s (%d)", &[Arg::Int(stack)]);
        }
    } else if equipped != 0 {
        let label = h.gui_string(STR_OWN);
        let l = label.cstr().to_vec();
        format_self(&mut name, b"%s (%s)", &[Arg::Str(Some(&l))]);
    } else {
        format_self(&mut name, b"%s ", &[]);
    }
    let lt = name.find_char(b'<', 0);
    let brace = name.find_char(b'{', 0);
    if lt != -1 || brace != -1 {
        let pc = h.player_character();
        h.set_parse_object(pc);
        let gender = h.object_gender();
        h.set_parse_gender(gender);
        h.set_parse_flag();
        h.parse_str(&mut name);
    }
    let grown = list.grow();
    debug_assert_eq!(grown as i32, at);
    let at = at as usize;
    list.data[at].name.assign(&name);
    list.data[at].id = h.item_id(item) | 0x4000_0000;
    list.data[at].callback = [if kind == 1 { callback::MEDICAL } else { callback::USE_ITEM }, 0, 0, 0];
    list.data[at].object = h.id_of(creature);
    let icon = h.item_icon(item);
    list.data[at].icon.assign_raw16(&icon);
    // Its ItemType is read into a local nothing reads.
    let base = h.item_base(item);
    let _type = h.base_item_type(base);
    if equipped != 0 {
        let base = h.item_base(item);
        if h.base_item_type(base) != 0x30 {
            let (_found, property) = h.item_property(item, 10, 0);
            let bit = u32::from(h.property_byte(property) & 1);
            list.data[at].flags = (list.data[at].flags & 0xffff_fffe) | bit;
        }
    }
}

pub fn grenade_entry(h: &mut impl BuildHost, creature: u32, list: &mut EntryList, item: u32, target: u32, counted: bool) {
    let at = list.count;
    if !h.grenade_filter(creature, item) {
        return;
    }
    let mut name = item_text(h, item);
    if counted {
        let stack = h.item_stack(item);
        if stack > 1 {
            format_self(&mut name, b"%s (%d)", &[Arg::Int(stack)]);
        }
    }
    list.grow();
    let at = at as usize;
    list.data[at].name.assign(&name);
    list.data[at].id = h.item_id(item) | 0x4000_0000;
    list.data[at].callback = [callback::THROW, 0, 0, 0];
    list.data[at].object = h.id_of(target);
    let icon = h.item_icon(item);
    list.data[at].icon.assign_raw16(&icon);
    list.data[at].count = h.item_stack(item);
}

/// The calls makes into the target and the other builders (each by its address in
/// the engine; the builders that are not this module's are the host's).
pub trait TargetHost: BuildHost {
    /// on the player character: the category (target_lists::category).
    fn category(&mut self, player: u32, target: u32) -> u32;
    /// The target's dispatch table cast at `slot` (0x2c creature, 0x14 door, 0x3c trigger, 0x4c placeable).
    fn cast(&mut self, object: u32, slot: u32) -> u32;
    /// A client placeable's dispatch table (IsHostile).
    fn is_hostile(&mut self, placeable: u32) -> u32;
    /// CSWCPlaceable::GetServerPlaceable.
    fn server_placeable(&mut self, placeable: u32) -> u32;
    /// CSWCObject::GetServerObject (0x7f2540).
    fn server_object(&mut self, object: u32) -> u32;
    /// CSWSObject::GetReputation(id, 0) on the server placeable.
    fn reputation(&mut self, server: u32, id: u32) -> i32;
    /// The other builders: `this`, then the game's arguments.
    fn builder(&mut self, at: Builder, this: u32, args: [u32; 3], list: &mut EntryList);
}

/// The builders hands to by address (their arguments in `TargetHost::builder`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builder {
    /// on the client placeable: (player, list, out).
    Placeable = 0x0084_2d40,
    /// on the client door: (player, list, out).
    Door = 0x0087_bec0,
    /// on the client trigger: (player, list, out).
    Trigger = 0x0087_e8a0,
    /// on the client creature: (player, list, out), Attack.
    Attack = 0x0077_e1f0,
    /// on the player character: (target, out), the hostile powers.
    HostilePowers = 0x0077_a4f0,
    CreatureGrenades = 0x0077_c6a0,
    PlaceableGrenades = 0x0077_c710,
}

pub fn target_entries(h: &mut impl TargetHost, player: u32, target: u32, list: u32, out: &mut EntryList) {
    let category = h.category(player, target);
    match category.wrapping_sub(1) {
        0 => {
            if h.cast(target, 0x4c) != 0 {
                let p = h.cast(target, 0x4c);
                h.builder(Builder::Placeable, p, [player, list, 0], out);
            } else if h.cast(target, 0x14) != 0 {
                let d = h.cast(target, 0x14);
                h.builder(Builder::Door, d, [player, list, 0], out);
            }
        }
        1 => {
            if h.cast(target, 0x3c) != 0 {
                let t = h.cast(target, 0x3c);
                h.builder(Builder::Trigger, t, [player, list, 0], out);
            }
        }
        2 => {
            if h.cast(target, 0x4c) == 0 {
                return;
            }
            let p = h.cast(target, 0x4c);
            if h.server_placeable(p) == 0 {
                return;
            }
            let p = h.cast(target, 0x4c);
            let _hostile = h.is_hostile(p);
            let so = h.server_object(player);
            let id = h.id_of(so);
            let p = h.cast(target, 0x4c);
            let sp = h.server_placeable(p);
            let _reputation = h.reputation(sp, id);
            if list == 1 || list == 2 {
                let p = h.cast(target, 0x4c);
                if h.is_hostile(p) != 0 {
                    let so = h.server_object(player);
                    let id = h.id_of(so);
                    let p = h.cast(target, 0x4c);
                    let sp = h.server_placeable(p);
                    if h.reputation(sp, id) <= 10 {
                        if list == 1 {
                            h.builder(Builder::HostilePowers, player, [target, 0, 0], out);
                        } else {
                            let p = h.cast(target, 0x4c);
                            h.builder(Builder::PlaceableGrenades, player, [0, p, 0], out);
                        }
                        return;
                    }
                }
            }
            let p = h.cast(target, 0x4c);
            h.builder(Builder::Placeable, p, [player, list, 0], out);
        }
        3 => match list {
            0 => {
                let c = h.cast(target, 0x2c);
                attack_feats(h, player, out, c);
                let c = h.cast(target, 0x2c);
                h.builder(Builder::Attack, c, [player, list, 0], out);
            }
            1 => h.builder(Builder::HostilePowers, player, [target, 0, 0], out),
            2 => {
                let c = h.cast(target, 0x2c);
                h.builder(Builder::CreatureGrenades, player, [0, c, 0], out);
            }
            _ => {}
        },
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host over a small table, logging every call.
    #[derive(Default)]
    struct T {
        log: Vec<String>,
        server: u32,
        server_stats: u32,
        server_feats: Vec<u16>,
        client_feats: Vec<u16>,
        restrict: u32,
        right_hand: u32,
        ranged: u8,
        global: i8,
        stack: i32,
        filter: bool,
        item_type: u8,
        property_byte: u8,
        item_text: &'static [u8],
        parsed: &'static [u8],
        category: u32,
        casts: Vec<(u32, u32)>,
        hostile: u32,
        reputation: i32,
    }

    impl BuildHost for T {
        fn id_of(&self, object: u32) -> u32 {
            object + 0x1000
        }
        fn client_stats(&self, _: u32) -> u32 {
            0x310
        }
        fn server_stats(&self, _: u32) -> u32 {
            self.server_stats
        }
        fn restrict_mode(&self, _: u32) -> u32 {
            self.restrict
        }
        fn client_item_base(&self, _: u32) -> u32 {
            7
        }
        fn base_ranged(&self, _: u32) -> u8 {
            self.ranged
        }
        fn base_item_type(&self, _: u32) -> u8 {
            self.item_type
        }
        fn feat_strref(&self, feat: u32) -> u32 {
            feat + 0x100
        }
        fn feat_icon(&self, feat: u32) -> [u8; 16] {
            let mut b = [0u8; 16];
            let t = format!("IP_FEAT{feat:X}");
            b[..t.len()].copy_from_slice(t.as_bytes());
            b
        }
        fn item_id(&self, item: u32) -> u32 {
            item + 0x2000
        }
        fn item_stack(&self, _: u32) -> i32 {
            self.stack
        }
        fn property_byte(&self, property: u32) -> u8 {
            if property == 0 { 0xff } else { self.property_byte }
        }
        fn server_creature(&mut self, c: u32) -> u32 {
            self.log.push(format!("GetServerCreature {c:#x}"));
            self.server
        }
        fn has_feat(&mut self, _: u32, feat: u16) -> bool {
            self.log.push(format!("HasFeat {feat:#x}"));
            self.server_feats.contains(&feat)
        }
        fn client_has_feat(&mut self, _: u32, feat: u16) -> bool {
            self.log.push(format!("{feat:#x}"));
            self.client_feats.contains(&feat)
        }
        fn get_feat(&mut self, feat: u16) -> u32 {
            self.log.push(format!("GetFeat {feat:#x}"));
            u32::from(feat) + 1
        }
        fn gui_string(&mut self, strref: u32) -> ExoString {
            self.log.push(format!("GetGUIString {strref:#x}"));
            ExoString::from_cstr(Some(if strref == STR_OWN { b"equipped" } else { b"Flurry" }))
        }
        fn feat_name(&mut self, feat: u32) -> ExoString {
            self.log.push(format!("{feat:#x}"));
            ExoString::from_cstr(Some(b"Droid Disable"))
        }
        fn global_number(&mut self, name: &[u8]) -> i8 {
            self.log.push(format!("global {}", String::from_utf8_lossy(name)));
            self.global
        }
        fn area(&mut self, _: u32) -> u32 {
            self.log.push("GetArea".into());
            9
        }
        fn equipped_item_id(&mut self, _: u32, slot: u32) -> u32 {
            self.log.push(format!("GetEquippedItemID {slot:#x}"));
            self.right_hand
        }
        fn client_object(&mut self, id: u32) -> u32 {
            self.log.push(format!("{id:#x}"));
            0x40
        }
        fn as_item(&mut self, _: u32) -> u32 {
            self.log.push("internal".into());
            0x41
        }
        fn base_item(&mut self, id: u32) -> u32 {
            self.log.push(format!("GetBaseItem {id}"));
            0x50
        }
        fn usable_filter(&mut self, _: u32, _: u32, equipped: u32, kind: u8) -> bool {
            self.log.push(format!("{equipped} {kind}"));
            self.filter
        }
        fn grenade_filter(&mut self, _: u32, _: u32) -> bool {
            self.log.push("internal".into());
            self.filter
        }
        fn player_language(&mut self) -> u32 {
            self.log.push("language".into());
            0
        }
        fn item_name(&mut self, _: u32, _: u32, out: &mut ExoString) {
            self.log.push("GetString".into());
            out.assign_cstr(Some(self.item_text));
        }
        fn item_icon(&mut self, _: u32) -> [u8; 16] {
            self.log.push("GetIcon".into());
            let mut b = [0u8; 16];
            b[..8].copy_from_slice(b"I_Medpac");
            b
        }
        fn item_base(&mut self, _: u32) -> u32 {
            self.log.push("CSWItem::GetBaseItem".into());
            0x60
        }
        fn item_property(&mut self, _: u32, kind: u16, _: u16) -> (bool, u32) {
            self.log.push(format!("{kind}"));
            (true, 0x70)
        }
        fn player_character(&mut self) -> u32 {
            self.log.push("GetPlayerCharacter".into());
            0x80
        }
        fn set_parse_object(&mut self, o: u32) {
            self.log.push(format!("tlk+0x58 {o:#x}"));
        }
        fn object_gender(&mut self) -> u8 {
            self.log.push("GetObjectGender".into());
            1
        }
        fn set_parse_gender(&mut self, g: u8) {
            self.log.push(format!("tlk+0x3c {g}"));
        }
        fn set_parse_flag(&mut self) {
            self.log.push("tlk+0x5c".into());
        }
        fn parse_str(&mut self, text: &mut ExoString) {
            self.log.push(format!("ParseStr {}", String::from_utf8_lossy(text.text())));
            text.assign_cstr(Some(self.parsed));
        }
    }

    impl TargetHost for T {
        fn category(&mut self, _: u32, _: u32) -> u32 {
            self.log.push("internal".into());
            self.category
        }
        fn cast(&mut self, _: u32, slot: u32) -> u32 {
            self.log.push(format!("cast {slot:#x}"));
            self.casts.iter().find(|c| c.0 == slot).map_or(0, |c| c.1)
        }
        fn is_hostile(&mut self, _: u32) -> u32 {
            self.log.push("internal".into());
            self.hostile
        }
        fn server_placeable(&mut self, p: u32) -> u32 {
            self.log.push("GetServerPlaceable".into());
            p + 1
        }
        fn server_object(&mut self, _: u32) -> u32 {
            self.log.push("GetServerObject".into());
            0x90
        }
        fn reputation(&mut self, _: u32, id: u32) -> i32 {
            self.log.push(format!("GetReputation {id:#x}"));
            self.reputation
        }
        fn builder(&mut self, at: Builder, this: u32, args: [u32; 3], _: &mut EntryList) {
            self.log.push(format!("{at:?} {this:#x} {:#x} {:#x}", args[0], args[1]));
        }
    }

    fn text(e: &ExeEntry) -> String {
        String::from_utf8_lossy(e.name.text()).into_owned()
    }

    /// : the last of the three when the first argument is any of them.
    #[test]
    fn pick_answers_the_last() {
        assert_eq!(pick(5, 5, 6, 7), 7);
        assert_eq!(pick(6, 5, 6, 7), 7);
        assert_eq!(pick(7, 5, 6, 7), 7);
        assert_eq!(pick(8, 5, 6, 7), 0);
        assert_eq!(pick(0, 5, 6, 0), 0);
    }

    /// /, and SetSize: the constructor's words, the copy's
    /// bits, a new block of exactly the size each time.
    #[test]
    fn the_entry_and_its_list() {
        let e = ExeEntry::constructed(0xdead_bee0);
        assert_eq!((e.id, e.callback, e.object, e.flags, e.count, e.byte_38), (u32::MAX, [0, 0, 0, u32::MAX], INVALID, 0xdead_bee1 & 0xffff_ffe1, 1, 0));
        assert!(e.name.is_null() && e.name.size == 0 && e.icon.0 == [0; 16]);
        let mut old = ExeEntry::constructed(0);
        old.name = ExoString::from_cstr(Some(b"Frag"));
        old.icon = ExoResRef([b'I', b'P', b'_', b'X', 0, 0xC1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        old.flags = 0xffff_ff16;
        old.byte_38 = 7;
        let mut copy = ExeEntry::constructed(0x100);
        copy.assign(&old);
        assert_eq!(copy.flags, 0x100 | 0x16);
        assert_eq!(copy.icon.0[..6], [b'i', b'p', b'_', b'x', 0, 0xC1]);
        assert_eq!((copy.name.size, copy.byte_38), (5, 7));
        let mut l = EntryList::default();
        l.set_size(1, &mut || 0);
        l.data[0].assign(&old);
        l.set_size(2, &mut || 0);
        assert_eq!((l.count, l.capacity, l.data.len()), (2, 2, 2));
        assert_eq!(text(&l.data[0]), "Frag");
        assert!(l.data[1].name.is_null());
        l.set_size(0, &mut || 0);
        assert_eq!((l.count, l.capacity, l.data.len()), (0, 0, 0));
    }

    /// : the server stats' HasFeat when the server creature has stats, else the client
    /// stats'; the first the creature has; -1 for none.
    #[test]
    fn the_best_of_three() {
        let mut h = T { server: 5, server_stats: 0x1198, server_feats: vec![0x13, 8], ..Default::default() };
        assert_eq!(best_feat(&mut h, 1, 0x51, 0x13, 8), 0x13);
        assert_eq!(h.log, ["GetServerCreature 0x1", "HasFeat 0x51", "HasFeat 0x13"]);
        let mut h = T { server: 5, server_stats: 0, client_feats: vec![8], ..Default::default() };
        assert_eq!(best_feat(&mut h, 1, 0x51, 0x13, 8), 8);
        assert_eq!(h.log, ["GetServerCreature 0x1", "0x51", "0x13", "0x8"]);
        let mut h = T::default();
        assert_eq!(best_feat(&mut h, 1, 0xdc, u32::MAX, u32::MAX), u32::MAX);
        assert_eq!(h.log[3], "0xffff");
    }

    /// : the feat's GUI string name, " (" + 0x9475 + ")" for the creature's own
    /// target, the callback's words, the id | 0x10000000, the feat's icon lowered.
    #[test]
    fn a_feat_entry() {
        let mut h = T::default();
        let mut l = EntryList::default();
        feat_entry(&mut h, 3, 0x35, &mut l, [callback::FEAT_ATTACK, 0, 0, 0], 3);
        feat_entry(&mut h, 3, 0x11, &mut l, [callback::FEAT_ATTACK, 0, 0, 0], 4);
        feat_entry(&mut h, 3, u32::MAX, &mut l, [callback::FEAT_ATTACK, 0, 0, 0], 4);
        assert_eq!(l.count, 2);
        assert_eq!(text(&l.data[0]), "Flurry (equipped)");
        assert_eq!(text(&l.data[1]), "Flurry");
        assert_eq!((l.data[0].id, l.data[0].object, l.data[0].callback), (0x1000_0035, 0x1003, [callback::FEAT_ATTACK, 0, 0, 0]));
        assert_eq!(&l.data[1].icon.0[..9], b"ip_feat12");
        assert_eq!(h.log, ["GetFeat 0x35", "GetGUIString 0x136", "GetGUIString 0x9475", "GetFeat 0x11", "GetGUIString 0x112"]);
    }

    /// : nothing without a server creature or in a restricted area; the ranged chains
    /// with a RangedWeapon in the right hand, else the melee ones and 0xdc.
    #[test]
    fn the_attack_feats() {
        let mut h = T { server: 5, server_stats: 1, server_feats: vec![0x35, 0x11, 0x12], right_hand: 0x77, ranged: 1, ..Default::default() };
        let mut l = EntryList::default();
        attack_feats(&mut h, 3, &mut l, 4);
        assert_eq!(l.entries().iter().map(|e| e.id).collect::<Vec<_>>(), vec![0x1000_0012]);
        h.ranged = 0;
        let mut l = EntryList::default();
        attack_feats(&mut h, 3, &mut l, 4);
        assert_eq!(l.entries().iter().map(|e| e.id).collect::<Vec<_>>(), vec![0x1000_0035, 0x1000_0011]);
        h.right_hand = INVALID;
        h.log.clear();
        let mut l = EntryList::default();
        attack_feats(&mut h, 3, &mut l, 4);
        assert_eq!(&h.log[..3], ["GetServerCreature 0x3", "GetArea", "GetEquippedItemID 0x10"]);
        assert_eq!(h.log[3], "GetServerCreature 0x3");
        h.restrict = 1;
        let mut l = EntryList::default();
        attack_feats(&mut h, 3, &mut l, 4);
        assert_eq!(l.count, 0);
    }

    /// : Disable (0xeb, spell 0x10d) unless the global is on, then Confusion (0xea
    /// 0xc9); named from the talk table, forced usable.
    #[test]
    fn the_droid_entry() {
        let mut h = T { client_feats: vec![0xea, 0xeb], ..Default::default() };
        let mut l = EntryList::default();
        droid_entry(&mut h, 3, &mut l, 4);
        assert_eq!((l.data[0].id, l.data[0].callback[0], l.data[0].flags & 0x1f), (0x2000_010d, callback::CAST, 1));
        assert_eq!(text(&l.data[0]), "Droid Disable");
        assert_eq!(h.log, ["global 000_Droid_Conf_Active", "0xeb", "GetFeat 0xeb", "0xec"]);
        h.global = 1;
        let mut l = EntryList::default();
        droid_entry(&mut h, 3, &mut l, 4);
        assert_eq!(l.data[0].id, 0x2000_00c9);
        h.client_feats = vec![];
        let mut l = EntryList::default();
        droid_entry(&mut h, 3, &mut l, 4);
        assert_eq!(l.count, 0);
    }

    /// CreateUsableItemEntry's four names, ParseStr on '<' or '{', the callbacks by kind, the
    /// equipped item's usable bit.
    #[test]
    fn a_usable_item_entry() {
        let name = |stack: i32, equipped: u32| {
            let mut h = T { filter: true, stack, item_text: b"Medpac", ..Default::default() };
            let mut l = EntryList::default();
            usable_item_entry(&mut h, 3, &mut l, 9, equipped, 1);
            text(&l.data[0])
        };
        assert_eq!(name(1, 0), "Medpac ");
        assert_eq!(name(3, 0), "Medpac (3)");
        assert_eq!(name(0, 1), "Medpac (equipped)");
        assert_eq!(name(2, 1), "Medpac (equipped) (2)");
        let mut h = T { filter: true, stack: 1, item_text: b"<FullName>'s kit", parsed: b"Meetra's kit", property_byte: 0, item_type: 3, ..Default::default() };
        let mut l = EntryList::default();
        usable_item_entry(&mut h, 3, &mut l, 9, 1, 2);
        assert_eq!(text(&l.data[0]), "Meetra's kit");
        assert_eq!((l.data[0].id, l.data[0].callback[0], l.data[0].object, l.data[0].flags & 1), (0x4000_2009, callback::USE_ITEM, 0x1003, 0));
        assert_eq!(&l.data[0].icon.0[..8], b"i_medpac");
        assert_eq!(
            h.log,
            [
                "1 2",
                "language",
                "GetString",
                "GetGUIString 0x9475",
                "GetPlayerCharacter",
                "tlk+0x58 0x80",
                "GetObjectGender",
                "tlk+0x3c 1",
                "tlk+0x5c",
                "ParseStr <FullName>'s kit (equipped)",
                "GetIcon",
                "CSWItem::GetBaseItem",
                "CSWItem::GetBaseItem",
                "10",
            ]
        );
        // ItemType 0x30 keeps the constructor's bit; the filter's no adds nothing.
        let mut h = T { filter: true, stack: 1, item_text: b"Gun", item_type: 0x30, ..Default::default() };
        let mut l = EntryList::default();
        usable_item_entry(&mut h, 3, &mut l, 9, 1, 1);
        assert_eq!((l.data[0].flags & 1, l.data[0].callback[0]), (1, callback::MEDICAL));
        h.filter = false;
        usable_item_entry(&mut h, 3, &mut l, 9, 1, 1);
        assert_eq!(l.count, 1);
    }

    #[test]
    fn a_grenade_entry() {
        let mut h = T { filter: true, stack: 3, item_text: b"Frag Grenade", ..Default::default() };
        let mut l = EntryList::default();
        grenade_entry(&mut h, 3, &mut l, 9, 4, false);
        grenade_entry(&mut h, 3, &mut l, 9, 4, true);
        assert_eq!((text(&l.data[0]), text(&l.data[1])), ("Frag Grenade".into(), "Frag Grenade (3)".into()));
        assert_eq!((l.data[1].count, l.data[1].object, l.data[1].callback[0]), (3, 0x1004, callback::THROW));
    }

    /// dispatch: a door, a hostile placeable's lists 1 and 2, a friendly one's
    /// and a hostile creature's three lists.
    #[test]
    fn the_target_dispatch() {
        let mut h = T { category: 1, casts: vec![(0x14, 0x30)], ..Default::default() };
        target_entries(&mut h, 2, 7, 1, &mut EntryList::default());
        assert_eq!(h.log, ["internal", "cast 0x4c", "cast 0x14", "cast 0x14", "Door 0x30 0x2 0x1"]);
        let mut h = T { category: 3, casts: vec![(0x4c, 0x50)], hostile: 1, reputation: 10, ..Default::default() };
        target_entries(&mut h, 2, 7, 2, &mut EntryList::default());
        assert_eq!(h.log.last().unwrap(), "PlaceableGrenades 0x2 0x0 0x50");
        h.reputation = 11;
        h.log.clear();
        target_entries(&mut h, 2, 7, 1, &mut EntryList::default());
        assert_eq!(h.log.last().unwrap(), "Placeable 0x50 0x2 0x1");
        assert_eq!(h.log.iter().filter(|l| l.starts_with("GetReputation")).count(), 2);
        let mut h = T { category: 4, casts: vec![(0x2c, 0x60)], server: 0, ..Default::default() };
        target_entries(&mut h, 2, 7, 0, &mut EntryList::default());
        assert_eq!(h.log, ["internal", "cast 0x2c", "GetServerCreature 0x2", "cast 0x2c", "Attack 0x60 0x2 0x0"]);
        h.log.clear();
        target_entries(&mut h, 2, 7, 1, &mut EntryList::default());
        assert_eq!(h.log, ["internal", "HostilePowers 0x2 0x7 0x0"]);
        h.category = 0;
        h.log.clear();
        target_entries(&mut h, 2, 7, 1, &mut EntryList::default());
        assert_eq!(h.log, ["internal"]);
    }
}
