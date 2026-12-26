//! Every function here is one of the game's, named after it, and appends exactly what it
//! appends, in its order, with its separators, number formats and quirks (the sums one function
//! carries from one group to the next, the strings one property leaves for the next, the
//! numbers `sscanf` doesn't find, the one header a duplicate property leaves dangling). Strings
//! are bytes as the game's are; [`Exo`] follows a CExoString through the game's `operator=`
//! (the buffer it keeps or frees, the size it allocates), so a caller can compare those too
//! and replay the assignments into a live string.
//!
//! What the functions read comes through [`Examine`]: the 2DA tables (CSWRules' by their
//! CTwoDimArrays field, the IPRP cost and param tables, and the subtype tables
//! `GetPropertyStrings` loads by name from itempropdef.2da's SubTypeResRef), the GUI strings
//! (`CClientExoApp::GetGUIString`: the talk table's text through `ParseStr`), the talk table's
//! plain text, the party table, the item's description. A [`Decline`] says why an answer is
//! left to the game (a table the game would read through null, a number it would print from
//! a stack slot nothing wrote).

use crate::Left;

/// Why an answer is left to the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decline(pub &'static str);

impl From<Left> for Decline {
    fn from(_: Left) -> Decline {
        Decline("an adapter read")
    }
}

impl std::fmt::Display for Decline {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

pub type Ans<T> = Result<T, Decline>;

/// An item property (CSWItemProperty, 0x1c bytes): the fields these functions read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Property {
    /// +0 PropertyName (itempropdef.2da row).
    pub kind: u16,
    /// +2 Subtype.
    pub subtype: u16,
    /// +4 CostTable.
    pub cost_table: u8,
    /// +6 CostValue.
    pub cost_value: u16,
    /// +8 Param1.
    pub param: u8,
    /// +9 Param1Value.
    pub param_value: u8,
    /// Useable's low byte (what PropertyUses tests).
    pub useable: u8,
    /// UsesPerDay.
    pub uses_per_day: u8,
    /// UpgradeType: the upgrade slot it needs, 0xff none.
    pub upgrade: u8,
}

/// What these functions read of a CSWSItem.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    /// : the baseitems.2da row.
    pub base: i32,
    pub active: Vec<Property>,
    pub passive: Vec<Property>,
    /// : the filled upgrade slots (a property with an upgrade type counts only while its
    /// bit is set).
    pub upgrades: u32,
    /// : the stack size (PropertyUses reads its low byte).
    pub stack: u32,
    pub charges: i32,
    pub max_charges: i32,
}

/// What these functions read of a base item (CSWBaseItem, 200 bytes; CSWBaseItemArray::Load
/// fills it from baseitems.2da).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Base {
    /// WeaponType: the weapon lines are shown when it isn't 0.
    pub weapon_type: u8,
    /// DamageFlags (GetDamageFlags answers 1 for 0).
    pub damage_flags: u32,
    /// RangedWeapon (a signed byte: shown when above 0).
    pub ranged: u8,
    /// WeaponSize (2: the "balanced" line).
    pub weapon_size: u8,
    pub num_dice: u8,
    pub die: u8,
    pub crit_threat: u8,
    pub crit_mult: u8,
    /// MaxAttackRange (f32).
    pub max_attack_range: f32,
    pub base_ac: u8,
    pub ac_enchant: u8,
    pub item_type: u8,
    pub dex_bonus: u8,
    pub req_feats: Vec<u16>,
}

/// The CSWRules tables these functions read, by their CTwoDimArrays field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rules {
    Gender,
    ItemPropDef,
    DamageCost,
    Poison,
    OnHitDuration,
    Feat,
    Subrace,
    IprpPc,
}

impl Rules {
    /// The C2DA* field in CTwoDimArrays.
    pub const fn field(self) -> usize {
        match self {
            Rules::Gender => 0x14,
            Rules::ItemPropDef => 0x3c,
            Rules::DamageCost => 0x44,
            Rules::Poison => 0x8c,
            Rules::OnHitDuration => 0xc4,
            Rules::Feat => 0xfc,
            Rules::Subrace => 0x130,
            Rules::IprpPc => 0x134,
        }
    }

    /// The resource Load2DArrays loads into it.
    pub const fn resref(self) -> &'static str {
        match self {
            Rules::Gender => "GENDER",
            Rules::ItemPropDef => "ItemPropDef",
            Rules::DamageCost => "IPRP_DAMAGECOST",
            Rules::Poison => "poison",
            Rules::OnHitDuration => "IPRP_ONHITDUR",
            Rules::Feat => "Feat",
            Rules::Subrace => "Subrace",
            Rules::IprpPc => "IPRP_PC",
        }
    }
}

/// A table a function reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Table<'a> {
    Rules(Rules),
    /// `CTwoDimArrays::GetIPRPCostTable(index)`.
    Cost(u8),
    /// `CTwoDimArrays::GetIPRPParamTable(index)`.
    Param(u8),
    /// A table `GetPropertyStrings` made with `new C2DA(resref)` and loaded ([`Examine::load`]).
    Loaded(&'a [u8]),
}

/// What the functions read.
pub trait Examine {
    /// `CSWBaseItemArray::GetBaseItem(id)`: None for the null entry.
    fn base_item(&mut self, id: i32) -> Ans<Option<Base>>;
    /// `C2DA::GetINTEntry(row, column name)`: the value it stores (None: left as it was) and
    /// whether it found the cell. A table that is null in the game is a Decline (it crashes).
    fn int(&mut self, table: Table<'_>, row: i32, column: &str) -> Ans<(Option<i32>, bool)>;
    /// `C2DA::GetCExoStringEntry(row, column name)`: the text its out-string then holds and
    /// whether it found the cell.
    fn string(&mut self, table: Table<'_>, row: i32, column: &str) -> Ans<(Vec<u8>, bool)>;
    /// `new C2DA(CResRef(resref)); Load2DArray`: whether it loaded (then `Table::Loaded`
    /// reads it).
    fn load(&mut self, resref: &[u8]) -> Ans<bool>;
    /// `CClientExoApp::GetGUIString(strref)`: the talk table's text through ParseStr.
    fn gui_string(&mut self, strref: u32) -> Ans<Vec<u8>>;
    /// `CTlkTable::GetSimpleString(strref)` on the client's talk table: no tokens.
    fn simple_string(&mut self, strref: u32) -> Ans<Vec<u8>>;
    /// The party table's player name, None without a party table.
    fn player_name(&mut self) -> Ans<Option<Vec<u8>>>;
    /// on the party table, None
    /// without a party table.
    fn party_npc(&mut self, index: i32) -> Ans<Option<i32>>;
    /// `CExoLocString::GetString(player language, 0)` of the item's identified description
    fn description(&mut self) -> Ans<Vec<u8>>;
}

// --- CExoString --------------------------------------------------------------------------------

/// A CExoString as the game's operators leave it: its text (None: a null buffer) and its
/// buffer size (+4), with every assignment made to it (for replaying into a live string).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exo {
    pub text: Option<Vec<u8>>,
    pub cap: u32,
    /// The texts assigned, in order (each through `operator=`).
    pub assigned: Vec<Vec<u8>>,
}

impl Exo {
    /// `CExoString`: null, size 0.
    pub fn new() -> Exo {
        Exo::default()
    }

    /// A string as it is in memory.
    pub fn from_live(text: Option<Vec<u8>>, cap: u32) -> Exo {
        Exo { text, cap, assigned: Vec::new() }
    }

    /// The text ("" for a null buffer).
    pub fn bytes(&self) -> &[u8] {
        self.text.as_deref().unwrap_or(&[])
    }

    /// `operator=(char const *)` / `operator=(CExoString const &)`: a
    /// buffer smaller than the text needs is freed first; an empty text frees it (null, 0)
    /// a new buffer is exactly the text plus its NUL.
    pub fn assign(&mut self, text: &[u8]) {
        let len = text.iter().position(|&b| b == 0).unwrap_or(text.len());
        let text = &text[..len];
        self.assigned.push(text.to_vec());
        if self.text.is_some() && (text.is_empty() || self.cap < len as u32 + 1) {
            self.text = None;
            self.cap = 0;
        }
        if text.is_empty() {
            return;
        }
        if self.text.is_none() {
            self.cap = len as u32 + 1;
        }
        self.text = Some(text.to_vec());
    }

    /// `*this = *this + piece` (operator+ makes the concatenation, null when both are
    /// empty; then operator=).
    pub fn append(&mut self, piece: &[u8]) {
        let mut all = self.bytes().to_vec();
        all.extend_from_slice(piece);
        self.assign(&all);
    }

    /// `*this = *this + a + b + ...`: the game's temporaries, then one `operator=` (appending
    /// the pieces one by one would give the same text but assign more often).
    pub fn append_all(&mut self, pieces: &[&[u8]]) {
        let mut all = self.bytes().to_vec();
        for p in pieces {
            all.extend_from_slice(p);
        }
        self.assign(&all);
    }
}

/// The four strings GetPropertyStrings fills: the property's name, its subtype's, its cost
/// value's and its param value's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Strings {
    pub name: Exo,
    pub subtype: Exo,
    pub cost: Exo,
    pub param: Exo,
}

// --- printf and sscanf as the C runtime does them ----------------------------------------------

/// A printf argument.
#[derive(Clone, Copy)]
pub enum Arg<'a> {
    Int(i32),
    /// A string's text pointer: None is a null pointer (MSVC prints "(null)").
    Str(Option<&'a [u8]>),
}

/// `Format` for the conversions these functions use: `%d`, `%s`, `%%`.
pub fn format(spec: &str, args: &[Arg]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut args = args.iter();
    let mut chars = spec.bytes();
    while let Some(c) = chars.next() {
        if c != b'%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some(b'%') => out.push(b'%'),
            Some(b'd') => {
                if let Some(Arg::Int(v)) = args.next() {
                    out.extend_from_slice(v.to_string().as_bytes());
                }
            }
            Some(b's') => match args.next() {
                Some(Arg::Str(Some(t))) => out.extend_from_slice(t),
                Some(Arg::Str(None)) => out.extend_from_slice(b"(null)"),
                _ => {}
            },
            _ => {}
        }
    }
    out
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// `sscanf(text, "%s <literal>%d", word, &number)` for the three formats these functions use
/// ("%s +%d", "%s -%d", "%s %d"): the word's length (the game's buffer holds 31 and a NUL) and
/// the number, None where sscanf stops before it (the variable keeps what it held).
pub fn scan_word_number(text: &[u8], literal: Option<u8>) -> (usize, Option<i32>) {
    let mut i = 0;
    while i < text.len() && is_space(text[i]) {
        i += 1;
    }
    let start = i;
    while i < text.len() && !is_space(text[i]) {
        i += 1;
    }
    let word = i - start;
    if word == 0 {
        return (0, None);
    }
    // The format's space: any whitespace.
    while i < text.len() && is_space(text[i]) {
        i += 1;
    }
    if let Some(l) = literal {
        if i >= text.len() || text[i] != l {
            return (word, None);
        }
        i += 1;
    }
    // %d: whitespace, a sign, digits.
    while i < text.len() && is_space(text[i]) {
        i += 1;
    }
    let mut negative = false;
    if i < text.len() && (text[i] == b'+' || text[i] == b'-') {
        negative = text[i] == b'-';
        i += 1;
    }
    let digits = i;
    let mut value: u32 = 0;
    while i < text.len() && text[i].is_ascii_digit() {
        value = value.wrapping_mul(10).wrapping_add((text[i] - b'0') as u32);
        i += 1;
    }
    if i == digits {
        return (word, None);
    }
    let value = if negative { value.wrapping_neg() } else { value } as i32;
    (word, Some(value))
}

/// The scanned word must fit the game's 32-byte buffer (a longer one overruns its stack).
fn scanned(text: &[u8], literal: Option<u8>, number: &mut Option<i32>) -> Ans<()> {
    let (word, value) = scan_word_number(text, literal);
    if word > 31 {
        return Err(Decline("sscanf's word overruns the game's buffer"));
    }
    if value.is_some() {
        *number = value;
    }
    Ok(())
}

/// `CExoString::Find(c, 0)`.
fn find(text: &[u8], c: u8) -> Option<usize> {
    text.iter().position(|&b| b == c)
}

/// `_ftol2_sse` (cvttsd2si): truncation, 0x80000000 out of range.
fn ftol(value: f32) -> i32 {
    let v = value as f64;
    if v.is_nan() || v <= -2_147_483_649.0 || v >= 2_147_483_648.0 { i32::MIN } else { v.trunc() as i32 }
}

// --- the item's properties ---------------------------------------------------------------------

/// Whether a property counts: no upgrade type, or its upgrade slot's bit is set.
pub fn live(item: &Item, p: &Property) -> bool {
    p.upgrade == 0xff || (1u32 << (p.upgrade & 31)) & item.upgrades != 0
}

/// (HasProperty): a live usable, then passive, property of the
/// type (and the subtype, unless it is 0).
pub fn has_property(item: &Item, kind: u16, subtype: u16) -> bool {
    item.active.iter().chain(&item.passive).any(|p| live(item, p) && p.kind == kind && (subtype == 0 || p.subtype == subtype))
}

/// : the first such property.
fn get_property(item: &Item, kind: u16, subtype: u16) -> Option<Property> {
    item.active.iter().chain(&item.passive).find(|p| live(item, p) && p.kind == kind && (subtype == 0 || p.subtype == subtype)).copied()
}

/// : a live passive property of the type and subtype with
/// a cost value above `value`.
pub fn passive_above(item: &Item, kind: u16, subtype: u16, value: u16) -> bool {
    item.passive.iter().any(|p| live(item, p) && p.kind == kind && p.subtype == subtype && p.cost_value > value)
}

/// : the uses a usable property shows, by its cost value (only
/// for CastSpell while Useable): 1 the stack's low byte; 2-6 the charges / 5, 4, 3, 2, 1 (with
/// charges above 0); 8-12 the uses per day; 14-18 one.
pub fn property_uses(item: &Item, index: u8) -> u16 {
    let Some(p) = item.active.get(index as usize) else { return 0 };
    if p.kind != 10 {
        return 0;
    }
    let useable = p.useable != 0;
    match p.cost_value {
        1 if useable => item.stack as u8 as u16,
        v @ 2..=6 if useable && item.charges > 0 => (item.charges / [5, 4, 3, 2, 1][v as usize - 2]) as u16,
        8..=12 if useable && p.uses_per_day > 0 => p.uses_per_day as u16,
        14..=18 if useable => 1,
        _ => 0,
    }
}

/// `CSWItem::GetBaseItem`: the game reads through a null entry (and crashes).
fn base<E: Examine + ?Sized>(e: &mut E, item: &Item) -> Ans<Base> {
    e.base_item(item.base)?.ok_or(Decline("a base item the table doesn't have"))
}

/// `CSWSItem::GetDamageFlags`: the base item's DamageFlags, 1 for 0 or no entry.
fn damage_flags<E: Examine + ?Sized>(e: &mut E, item: &Item) -> Ans<u32> {
    let flags = e.base_item(item.base)?.map_or(0, |b| b.damage_flags);
    Ok(if flags == 0 { 1 } else { flags })
}

fn gui<E: Examine + ?Sized>(e: &mut E, strref: u32) -> Ans<Vec<u8>> {
    e.gui_string(strref)
}

/// A GetINTEntry into a variable that may not have been written yet.
fn int_into<E: Examine + ?Sized>(e: &mut E, table: Table<'_>, row: i32, column: &str, into: &mut Option<i32>) -> Ans<bool> {
    let (value, found) = e.int(table, row, column)?;
    if value.is_some() {
        *into = value;
    }
    Ok(found)
}

/// A variable the game prints that may not have been written.
fn written(v: Option<i32>) -> Ans<i32> {
    v.ok_or(Decline("a value the game never wrote"))
}

/// `CSWSItem::GetPropertyDamageRange(value)`: IPRP_DAMAGECOST's row: NumDice not
/// found, (value, value); 0 dice, (1, value); else (NumDice, NumDice * Die).
pub fn damage_range<E: Examine + ?Sized>(e: &mut E, value: u16) -> Ans<(i32, i32)> {
    let table = Table::Rules(Rules::DamageCost);
    let (dice, found) = e.int(table, value as i32, "NumDice")?;
    if !found {
        return Ok((value as i32, value as i32));
    }
    let dice = dice.unwrap_or(0);
    if dice == 0 {
        return Ok((1, value as i32));
    }
    let die = e.int(table, value as i32, "Die")?.0.unwrap_or(0);
    Ok((dice, dice.wrapping_mul(die)))
}

/// `CSWSItem::GetPropertyChanceDurationDC(value, row)`: IPRP_ONHITDUR's
/// EffectChance and DurationRounds at the row, IPRP_ONHITDC's (cost table 25) Value at
/// `value`, all through one variable.
pub fn chance_duration_dc<E: Examine + ?Sized>(e: &mut E, value: u16, row: u8) -> Ans<(i32, i32, i32)> {
    let mut v = None;
    int_into(e, Table::Rules(Rules::OnHitDuration), row as i32, "EffectChance", &mut v)?;
    let chance = written(v)?;
    int_into(e, Table::Rules(Rules::OnHitDuration), row as i32, "DurationRounds", &mut v)?;
    let duration = written(v)?;
    int_into(e, Table::Cost(25), value as i32, "Value", &mut v)?;
    Ok((chance, duration, written(v)?))
}

// --- GetPropertyStrings ------------------------------------------------------------------------

/// - name: itempropdef.2da's Name (none found: nothing at all is assigned)
/// - subtype: the table SubTypeResRef names (loaded anew), its Name at the subtype
/// - cost (a cost value other than 0xffff): the IPRP cost table CostTableResRef numbers, its
/// Name at the cost value, when above 0
/// - param (a param value other than 0xff): the param table Param1ResRef numbers (or the
/// subtype table's Param1ResRef), its Name at the param value.
///
/// The strref is one variable throughout: a cell that doesn't store keeps the last one. With
/// `flag` set (no caller in the examine text sets it) some names are swapped for shorter ones.
pub fn property_strings<E: Examine + ?Sized>(e: &mut E, kind: u16, subtype: u16, cost_value: u16, param_value: u8, s: &mut Strings, flag: bool) -> Ans<()> {
    let defs = Table::Rules(Rules::ItemPropDef);
    let mut strref = Some(-1);
    if !int_into(e, defs, kind as i32, "Name", &mut strref)? {
        return Ok(());
    }
    let mut strref = written(strref)?;
    if flag {
        strref = match strref {
            0x2a0 => 0x1fb8b,
            0x293 | 0x2a6 | 0x2a8 | 0x2c1 | 0xbb8e => -1,
            0x296 => 0x1fb8f,
            0x2bc => 0x1fb8a,
            0x2a1 => 0x1fb8d,
            0x2a3 => 0x2ae,
            other => other,
        };
    }
    if strref != -1 {
        let text = gui(e, strref as u32)?;
        s.name.assign(&text);
    }
    let (resref, found) = e.string(defs, kind as i32, "SubTypeResRef")?;
    if found {
        if !e.load(&resref)? {
            return Ok(());
        }
        let (v, _) = e.int(Table::Loaded(&resref), subtype as i32, "Name")?;
        if let Some(v) = v {
            strref = v;
        }
        if flag {
            match strref {
                0x2d7 | 0 | 0x2d8 => strref = -1,
                0x2d9 | 0x31c | 0x2da | 0x31d => {
                    s.name.assign(b"");
                    return Ok(());
                }
                0x2db | 0x31e => strref = 0x9698,
                _ => {}
            }
        }
        let text = gui(e, strref as u32)?;
        s.subtype.assign(&text);
    }
    // The table index (a stack variable nothing initialises).
    let mut index: Option<i32> = None;
    if cost_value != 0xffff && int_into(e, defs, kind as i32, "CostTableResRef", &mut index)? {
        let table = Table::Cost(written(index)? as u8);
        let (v, _) = e.int(table, cost_value as i32, "Name")?;
        if let Some(v) = v {
            strref = v;
        }
        if strref > 0 {
            let text = gui(e, strref as u32)?;
            s.cost.assign(&text);
        }
    }
    if param_value != 0xff {
        if int_into(e, defs, kind as i32, "Param1ResRef", &mut index)? {
            let (v, _) = e.int(Table::Param(written(index)? as u8), param_value as i32, "Name")?;
            if let Some(v) = v {
                strref = v;
            }
            let text = gui(e, strref as u32)?;
            s.param.assign(&text);
        } else {
            let (resref, found) = e.string(defs, kind as i32, "SubTypeResRef")?;
            if found {
                if !e.load(&resref)? {
                    return Ok(());
                }
                if int_into(e, Table::Loaded(&resref), subtype as i32, "Param1ResRef", &mut index)? {
                    let (v, _) = e.int(Table::Param(written(index)? as u8), param_value as i32, "Name")?;
                    if let Some(v) = v {
                        strref = v;
                    }
                    let text = gui(e, strref as u32)?;
                    s.param.assign(&text);
                }
            }
        }
    }
    Ok(())
}

// --- the writers ---------------------------------------------------------------------------------

const COLON_LINE: &[u8] = b":\n";
const COLON: &[u8] = b": ";
const NL: &[u8] = b"\n";
const NL2: &[u8] = b"\n\n";

/// The header a section writes before its first line: the GUI string and ":\n".
fn header<E: Examine + ?Sized>(e: &mut E, out: &mut Exo, strref: u32) -> Ans<()> {
    let text = gui(e, strref)?;
    out.append_all(&[&text, COLON_LINE]);
    Ok(())
}

/// : UseLimitationAttribute (type 69): "Attributes Required:", then per property
/// the ability's "Minimum..." label (subtypes 0-5) and IPRP_ATTRIBCOST's (cost table 26) Value
/// at the cost value.
pub fn attributes_required<E: Examine + ?Sized>(e: &mut E, item: &Item, out: &mut Exo) -> Ans<()> {
    let mut shown = false;
    let mut value: Option<i32> = None;
    if has_property(item, 0x45, 0) {
        for p in &item.passive {
            if !live(item, p) || p.kind != 0x45 {
                continue;
            }
            if !shown {
                header(e, out, 0x1cb5d)?;
                shown = true;
            }
            int_into(e, Table::Cost(0x1a), p.cost_value as i32, "Value", &mut value)?;
            if p.subtype <= 5 {
                let label = gui(e, 0x1cb57 + p.subtype as u32)?;
                out.append_all(&[&label, COLON]);
            }
            let number = format("%d", &[Arg::Int(written(value)?)]);
            out.append_all(&[&number, NL]);
        }
    }
    if shown {
        out.append(NL);
    }
    Ok(())
}

/// A feat's name as the feat lists show it: "Group: Feat" becomes "Group - Feat" (Left of the
/// colon, " - ", then the rest after the colon, its space included).
fn feat_line(text: &[u8]) -> Vec<u8> {
    match find(text, b':') {
        Some(pos) => {
            let left = &text[..pos];
            let right = &text[pos + 1..];
            [left, b" - ", right].concat()
        }
        None => text.to_vec(),
    }
}

/// : "Feats Required:": the base item's required feats (of the armour
/// proficiencies 4, 5 and 6 only the one the list ends on: 4 over 6 over 5), then each
/// Use_Limitation_Feat property's feat (type 57), each feat.2da's NAME.
pub fn feats_required<E: Examine + ?Sized>(e: &mut E, item: &Item, out: &mut Exo) -> Ans<()> {
    let b = base(e, item)?;
    let mut shown = false;
    let mut armor = 5;
    for &feat in &b.req_feats {
        if feat == 6 && armor == 5 {
            armor = 6;
        }
        if feat == 4 && (armor == 5 || armor == 6) {
            armor = 4;
        }
    }
    let mut strref: Option<i32> = None;
    let line = |e: &mut E, out: &mut Exo, shown: &mut bool, feat: i32, strref: &mut Option<i32>| -> Ans<()> {
        if !*shown {
            header(e, out, 0x9688)?;
            *shown = true;
        }
        int_into(e, Table::Rules(Rules::Feat), feat, "NAME", strref)?;
        let text = gui(e, written(*strref)? as u32)?;
        out.append_all(&[&feat_line(&text), NL]);
        Ok(())
    };
    for &feat in &b.req_feats {
        let feat = feat as i32;
        if feat <= 0 || (matches!(feat, 4..=6) && feat != armor) {
            continue;
        }
        line(e, out, &mut shown, feat, &mut strref)?;
    }
    if has_property(item, 0x39, 0) {
        for p in &item.passive {
            if !live(item, p) || p.kind != 0x39 || p.subtype == 0 {
                continue;
            }
            line(e, out, &mut shown, p.subtype as i32, &mut strref)?;
        }
    }
    if shown {
        out.append(NL);
    }
    Ok(())
}

/// The use limitations that list one table's NAME per property: gender (type
/// 60, gender.2da, "Gender Required") and subrace (type 61, subrace.2da
/// "Race Required").
fn limitation<E: Examine + ?Sized>(e: &mut E, item: &Item, out: &mut Exo, kind: u16, table: Rules, title: u32) -> Ans<()> {
    let mut shown = false;
    let mut strref: Option<i32> = None;
    if has_property(item, kind, 0) {
        for p in &item.passive {
            if !live(item, p) || p.kind != kind {
                continue;
            }
            if !shown {
                header(e, out, title)?;
                shown = true;
            }
            int_into(e, Table::Rules(table), p.subtype as i32, "NAME", &mut strref)?;
            let text = gui(e, written(strref)? as u32)?;
            out.append_all(&[&text, NL]);
        }
    }
    if shown {
        out.append(NL);
    }
    Ok(())
}

/// : UseLimitationGender.
pub fn gender_required<E: Examine + ?Sized>(e: &mut E, item: &Item, out: &mut Exo) -> Ans<()> {
    limitation(e, item, out, 0x3c, Rules::Gender, 0xbb7b)
}

/// : UseLimitationSubrace.
pub fn race_required<E: Examine + ?Sized>(e: &mut E, item: &Item, out: &mut Exo) -> Ans<()> {
    limitation(e, item, out, 0x3d, Rules::Subrace, 0xbb8d)
}

/// : UseLimitationPC (type 62), "Useable By": subtype 0 is the player's name
/// (the party table's; without one the line repeats the last), others IPRP_PC's NAME.
pub fn useable_by<E: Examine + ?Sized>(e: &mut E, item: &Item, out: &mut Exo) -> Ans<()> {
    let mut shown = false;
    let mut line: Vec<u8> = Vec::new();
    let mut strref: Option<i32> = None;
    if has_property(item, 0x3e, 0) {
        for p in &item.passive {
            if !live(item, p) || p.kind != 0x3e {
                continue;
            }
            if !shown {
                header(e, out, 0xbb9a)?;
                shown = true;
            }
            if p.subtype == 0 {
                if let Some(name) = e.player_name()? {
                    line = name;
                }
            } else {
                int_into(e, Table::Rules(Rules::IprpPc), p.subtype as i32, "NAME", &mut strref)?;
                line = gui(e, written(strref)? as u32)?;
            }
            out.append_all(&[&line, NL]);
        }
    }
    if shown {
        out.append(NL);
    }
    Ok(())
}

/// : with Bao-Dur's slot in the party table set (not -1), the items he can't
/// equip (base items 35-37, 97-99, 102): "Cannot Equip:" and "Bao-Dur".
pub fn cannot_equip<E: Examine + ?Sized>(e: &mut E, item: &Item, out: &mut Exo) -> Ans<()> {
    let bao_dur = matches!(e.party_npc(1)?, Some(v) if v != -1);
    let mut shown = false;
    if bao_dur && matches!(item.base, 0x23 | 0x24 | 0x25 | 0x61 | 0x62 | 0x63 | 0x66) {
        header(e, out, 0x1fe1e)?;
        shown = true;
        let name = gui(e, 0x18e9d)?;
        out.append_all(&[&name, NL]);
    }
    if shown {
        out.append(NL);
    }
    Ok(())
}

/// : the damage types of a DamageFlags value: "Physical" (bits 0-2:
/// assigned, not appended), then each of bits 3-13 appended, ", " between.
pub fn damage_types<E: Examine + ?Sized>(e: &mut E, flags: u32, out: &mut Exo) -> Ans<()> {
    let mut count = 0;
    if flags & 7 != 0 {
        let text = gui(e, 0x9698)?;
        out.assign(&text);
        count += 1;
    }
    const NAMES: [u32; 11] = [0x9699, 0x969a, 0x969b, 0x969c, 0x969d, 0x969e, 0x969f, 0x96a0, 0x96a1, 0x96a2, 0xa3af];
    for (bit, strref) in (3..=13).zip(NAMES) {
        if (flags >> bit) & 1 == 0 {
            continue;
        }
        if count > 0 {
            out.append(b", ");
        }
        let text = gui(e, strref)?;
        out.append(&text);
        count += 1;
    }
    Ok(())
}

fn plus_range(lo: i32, hi: i32) -> Vec<u8> {
    if lo == hi { format("+%d", &[Arg::Int(lo)]) } else { format("+%d-%d", &[Arg::Int(lo), Arg::Int(hi)]) }
}

/// `CSWSItem::AddDamageProperties`: the weapon's damage line ("Damage: 1" with
/// DamageNone; else the base dice plus Enhancement, less DamagePenalty, plus the Damage
/// properties of the weapon's own damage types; gloves (base item 45) "+max"), the bonuses vs.
/// alignment groups and racial types, damage reduction ("Name: +n (cost)"), and the extra damage
/// of other types ("Damage Bonus: +a Type, +b-c Type", the physical ones as one "Physical").
pub fn damage<E: Examine + ?Sized>(e: &mut E, item: &Item, out: &mut Exo) -> Ans<()> {
    // The base damage.
    if has_property(item, 0x1f, 0) {
        let label = gui(e, 0x7a99)?;
        out.append_all(&[&label, COLON]);
        out.append(b"1\n");
    } else {
        let b = e.base_item(item.base)?.ok_or(Decline("a base item the table doesn't have"))?;
        let mut lo = b.num_dice as i32;
        let mut hi = (b.num_dice as i32) * (b.die as i32);
        let mut types = Exo::new();
        let flags = damage_flags(e, item)?;
        damage_types(e, flags, &mut types)?;
        if has_property(item, 0xf, 0) || has_property(item, 5, 0) || has_property(item, 0xb, 0) {
            for p in &item.passive {
                if !live(item, p) {
                    continue;
                }
                if p.kind == 5 {
                    lo += p.cost_value as i32;
                    hi += p.cost_value as i32;
                }
                if p.kind == 0xf {
                    lo -= p.cost_value as i32;
                    hi -= p.cost_value as i32;
                }
                if p.kind == 0xb && (damage_flags(e, item)? >> (p.subtype as u8 & 31)) & 1 != 0 {
                    let (a, z) = damage_range(e, p.cost_value)?;
                    lo += a;
                    hi += z;
                }
            }
        }
        if lo <= 0 {
            lo = 1;
        }
        if hi != 0 {
            let label = gui(e, 0x7a99)?;
            out.append_all(&[&label, COLON]);
            if item.base == 0x2d {
                if !types.bytes().is_empty() {
                    out.append_all(&[types.bytes(), b" "]);
                }
                out.append_all(&[b"+", hi.to_string().as_bytes(), NL2]);
            } else {
                if !types.bytes().is_empty() {
                    out.append_all(&[types.bytes(), b", "]);
                }
                out.append(&format("%d-%d\n\n", &[Arg::Int(lo), Arg::Int(hi)]));
            }
        }
    }

    // Against alignment groups (type 12) and racial types (13): one line each, the sum of
    // their ranges, named by the last one's strings.
    let mut s = Strings::default();
    for (kind, end) in [(0xcu16, NL), (0xd, NL2)] {
        if !has_property(item, kind, 0) {
            continue;
        }
        let (mut lo, mut hi, mut last, mut any) = (0, 0, None, false);
        for p in &item.passive {
            if !live(item, p) {
                continue;
            }
            if p.kind == kind {
                last = Some(*p);
                let (a, z) = damage_range(e, p.cost_value)?;
                lo += a;
                hi += z;
            }
            any = true;
        }
        if !any {
            continue;
        }
        let p = last.ok_or(Decline("the property list changed"))?;
        property_strings(e, p.kind, p.subtype, 0xffff, p.param_value, &mut s, false)?;
        s.cost.assign(&plus_range(lo, hi));
        let vs = gui(e, 0x573)?;
        out.append_all(&[s.param.bytes(), COLON, s.cost.bytes(), b" ", &vs, b" ", s.subtype.bytes(), end]);
    }

    // DamageReduced (type 16): "Name: +n (cost)", the highest of each subtype only. The
    // number is sscanf("%s +%d") of the subtype's text ("Bonus +2"), into a variable the
    // function keeps.
    let mut number: Option<i32> = None;
    if has_property(item, 0x10, 0) {
        for p in &item.passive {
            if !live(item, p) || p.kind != 0x10 || passive_above(item, p.kind, p.subtype, p.cost_value) {
                continue;
            }
            let mut s = Strings::default();
            property_strings(e, p.kind, p.subtype, p.cost_value, 0xff, &mut s, false)?;
            scanned(s.subtype.bytes(), Some(b'+'), &mut number)?;
            let n = format("%d", &[Arg::Int(written(number)?)]);
            out.append_all(&[s.name.bytes(), b": +", &n]);
            out.append_all(&[b" (", s.cost.bytes(), b")\n\n"]);
        }
    }

    // Damage (type 11) of the types the weapon doesn't deal: "Damage Bonus: " once, then per
    // subtype (the physical ones 0-2 as one) the sum of their ranges and the type.
    if has_property(item, 0xb, 0) {
        let mut started = false;
        for (i, p) in item.passive.iter().enumerate() {
            if !live(item, p) || p.kind != 0xb {
                continue;
            }
            if (damage_flags(e, item)? >> (p.subtype as u8 & 31)) & 1 != 0 {
                continue;
            }
            let mut s = Strings::default();
            property_strings(e, p.kind, p.subtype, p.cost_value, 0xff, &mut s, false)?;
            if !started {
                out.append_all(&[s.name.bytes(), COLON]);
            }
            let physical = |sub: u16| sub <= 2;
            let (mut lo, mut hi, mut duplicate) = (0, 0, false);
            for (j, q) in item.passive.iter().enumerate() {
                if !live(item, q) || q.kind != 0xb {
                    continue;
                }
                if p.subtype != q.subtype && !(physical(p.subtype) && physical(q.subtype)) {
                    continue;
                }
                if j < i {
                    duplicate = true;
                    break;
                }
                let (a, z) = damage_range(e, q.cost_value)?;
                lo += a;
                hi += if a == z { a } else { z };
            }
            if duplicate {
                continue;
            }
            let amount = plus_range(lo, hi);
            if physical(p.subtype) {
                let text = gui(e, 0x9698)?;
                s.subtype.assign(&text);
            }
            if !started {
                out.append_all(&[&amount, b" ", s.subtype.bytes()]);
                started = true;
            } else {
                out.append_all(&[b", ", &amount, b" ", s.subtype.bytes()]);
            }
        }
        if started {
            out.append(NL2);
        }
    }
    Ok(())
}

/// `CSWSItem::AddRangeProperties`: a ranged weapon's "Range: %dm" (MaxAttackRange
/// truncated), then "\n".
pub fn range<E: Examine + ?Sized>(e: &mut E, item: &Item, out: &mut Exo) -> Ans<()> {
    let b = base(e, item)?;
    if (b.ranged as i8) <= 0 {
        return Ok(());
    }
    let label = gui(e, 0x96a5)?;
    let line = format("%s: %dm\n", &[Arg::Str(Some(&label)), Arg::Int(ftol(b.max_attack_range))]);
    out.append_all(&[&line, NL]);
    Ok(())
}

/// `CSWSItem::AddCriticalThreatProperties`: "Critical Threat:" and "t-20,xm" (Keen
/// doubles the threat range), with the Massive_Criticals' (type 49) damage summed: " +a-b".
pub fn critical_threat<E: Examine + ?Sized>(e: &mut E, item: &Item, out: &mut Exo) -> Ans<()> {
    header(e, out, 0x96ab)?;
    let b = base(e, item)?;
    let mut threat = b.crit_threat as i32;
    let mult = b.crit_mult as i32;
    if has_property(item, 0x1c, 0) {
        threat <<= 1;
    }
    let (mut lo, mut hi) = (0, 0);
    if has_property(item, 0x31, 0) {
        for p in &item.passive {
            if live(item, p) && p.kind == 0x31 {
                let (a, z) = damage_range(e, p.cost_value)?;
                lo += a;
                hi += z;
            }
        }
    }
    let line = if lo == 0 && hi == 0 {
        format("%d-20,x%d\n", &[Arg::Int(0x14 - threat + 1), Arg::Int(mult)])
    } else {
        format("%d-20,x%d +%d-%d\n", &[Arg::Int(0x14 - threat + 1), Arg::Int(mult), Arg::Int(lo), Arg::Int(hi)])
    };
    out.append_all(&[&line, NL]);
    Ok(())
}

/// `CSWSItem::AddOnHitProperties`: per OnHit property (type 32) by its subtype:
/// 0-5 chance, duration and DC; 6, 8, 9 the param and cost; 7 the poison's DC_SAVE; 10 the
/// cost; 11 the DC alone.
pub fn on_hit<E: Examine + ?Sized>(e: &mut E, item: &Item, out: &mut Exo) -> Ans<()> {
    if !has_property(item, 0x20, 0) {
        return Ok(());
    }
    let mut s = Strings::default();
    let mut text = Exo::new();
    // The DC: one variable for GetPropertyChanceDurationDC's answer and poison.2da's DC_SAVE.
    let mut dc_var: Option<i32> = None;
    for p in &item.passive {
        if !live(item, p) || p.kind != 0x20 {
            continue;
        }
        property_strings(e, p.kind, p.subtype, 0xffff, 0xff, &mut s, false)?;
        let on_hit = |e: &mut E, out: &mut Exo, s: &Strings, with_subtype: bool| -> Ans<()> {
            let label = gui(e, 0x96b7)?;
            if with_subtype {
                out.append_all(&[&label, COLON, s.subtype.bytes(), b" "]);
            } else {
                out.append_all(&[&label, COLON]);
            }
            Ok(())
        };
        match p.subtype {
            0..=5 => {
                on_hit(e, out, &s, true)?;
                let (chance, duration, dc) = chance_duration_dc(e, p.cost_value, p.param_value)?;
                dc_var = Some(dc);
                let dc_label = gui(e, 0xbe74)?;
                let seconds = gui(e, 0xbb06)?;
                let chance_label = gui(e, 0x96ae)?;
                text.assign(&format(
                    "%d%% %s, %d %s, %s %d\n",
                    &[Arg::Int(chance), Arg::Str(Some(&chance_label)), Arg::Int(duration.wrapping_mul(3)), Arg::Str(Some(&seconds)), Arg::Str(Some(&dc_label)), Arg::Int(dc)],
                ));
                out.append_all(&[text.bytes(), NL]);
            }
            6 | 8 | 9 => {
                on_hit(e, out, &s, true)?;
                property_strings(e, p.kind, p.subtype, p.cost_value, p.param_value, &mut s, false)?;
                out.append_all(&[s.param.bytes(), b" ", s.cost.bytes(), NL2]);
            }
            7 => {
                on_hit(e, out, &s, false)?;
                property_strings(e, p.kind, p.subtype, p.cost_value, p.param_value, &mut s, false)?;
                int_into(e, Table::Rules(Rules::Poison), p.param_value as i32, "DC_SAVE", &mut dc_var)?;
                let dc_label = gui(e, 0xbe74)?;
                out.append_all(&[s.param.bytes(), b" ", &dc_label, b" ", written(dc_var)?.to_string().as_bytes(), NL2]);
            }
            10 => {
                on_hit(e, out, &s, true)?;
                property_strings(e, p.kind, p.subtype, p.cost_value, p.param_value, &mut s, false)?;
                out.append_all(&[b", ", s.cost.bytes(), NL2]);
            }
            11 => {
                on_hit(e, out, &s, true)?;
                let (_, _, dc) = chance_duration_dc(e, p.cost_value, p.param_value)?;
                dc_var = Some(dc);
                let dc_label = gui(e, 0xbe74)?;
                text.assign(&format("%s %d\n", &[Arg::Str(Some(&dc_label)), Arg::Int(dc)]));
                out.append_all(&[text.bytes(), NL]);
            }
            _ => {}
        }
    }
    Ok(())
}

/// : a balanced weapon (WeaponSize 2): GUI string 42145 and "\n\n".
pub fn balanced<E: Examine + ?Sized>(e: &mut E, item: &Item, out: &mut Exo) -> Ans<()> {
    let b = base(e, item)?;
    if b.weapon_size == 2 {
        let text = gui(e, 0xa4a1)?;
        out.append_all(&[&text, NL2]);
    }
    Ok(())
}

pub fn attack_bonus_strings<E: Examine + ?Sized>(e: &mut E, item: &Item, kind: u16, out: &mut Exo) -> Ans<()> {
    let mut sum: i32 = 0;
    let mut s = Strings::default();
    if !has_property(item, kind, 0) {
        return Ok(());
    }
    for (i, p) in item.passive.iter().enumerate() {
        if !live(item, p) || p.kind != kind {
            continue;
        }
        let mut duplicate = false;
        for (j, q) in item.passive.iter().enumerate() {
            if !live(item, q) || q.kind != kind || q.subtype != p.subtype {
                continue;
            }
            if j < i {
                duplicate = true;
                break;
            }
            sum += q.cost_value as i32;
        }
        if duplicate {
            continue;
        }
        property_strings(e, p.kind, p.subtype, p.cost_value, 0xff, &mut s, false)?;
        let vs = gui(e, 0x573)?;
        out.append_all(&[b"+", sum.to_string().as_bytes(), b" ", &vs, b" ", s.subtype.bytes(), NL]);
    }
    Ok(())
}

/// `CSWSItem::AddAttackModifierProperties`: "Attack Modifier: n" (Enhancement and
/// AttackBonus less AttackPenalty and ToHitPenalty, by cost value; gloves add " when
/// unarmed"), the bonuses vs. alignment groups and racial types, then "\n" (always).
pub fn attack_modifiers<E: Examine + ?Sized>(e: &mut E, item: &Item, out: &mut Exo) -> Ans<()> {
    let mut sum: i32 = 0;
    if [0x26, 8, 0x29, 5].iter().any(|&k| has_property(item, k, 0)) {
        for p in &item.passive {
            if !live(item, p) {
                continue;
            }
            if p.kind == 5 || p.kind == 0x26 {
                sum += p.cost_value as i32;
            }
            if p.kind == 8 || p.kind == 0x29 {
                sum -= p.cost_value as i32;
            }
        }
    }
    let unarmed = e.simple_string(0x1bdf0)?;
    // The CExoString goes to %s by value: its text pointer (null for an empty string).
    let unarmed = (!unarmed.is_empty()).then_some(&unarmed[..]);
    let gloves = item.base == 0x2d;
    if sum != 0 {
        let label = gui(e, 0x96a6)?;
        let spec = match (sum < 0, gloves) {
            (true, true) => "%s: %d%s\n",
            (true, false) => "%s: %d\n",
            (false, true) => "%s: +%d%s\n",
            (false, false) => "%s: +%d\n",
        };
        let line = format(spec, &[Arg::Str(Some(&label)), Arg::Int(sum), Arg::Str(unarmed)]);
        out.append(&line);
    }
    if [6, 7, 0x27, 0x28].iter().any(|&k| has_property(item, k, 0)) {
        if sum == 0 {
            let label = gui(e, 0x96a6)?;
            out.append_all(&[&label, COLON]);
        }
        for kind in [6, 7, 0x27, 0x28] {
            attack_bonus_strings(e, item, kind, out)?;
        }
    }
    out.append(NL);
    Ok(())
}

/// : "Defense Bonus: n" (BaseAC, the Armor properties - only the highest of a
/// subtype where the base item has AC_Enchant - less one DecreaseAC), "Max Dexterity Bonus: +n"
/// (DEXBONUS plus DEXBonusMax properties, for any ItemType but 15), and the defense bonuses vs.
/// alignment groups, damage types, racial types (types 2-4: "+cost vs. Subtype") and the
/// immunities and resistances (14, 17: "Name: cost vs. Subtype").
pub fn defense<E: Examine + ?Sized>(e: &mut E, item: &Item, out: &mut Exo) -> Ans<()> {
    let b = base(e, item)?;
    let mut ac = b.base_ac as i32;
    if has_property(item, 1, 0) {
        for p in &item.passive {
            if !live(item, p) || p.kind != 1 {
                continue;
            }
            if b.ac_enchant != 0 && passive_above(item, p.kind, p.subtype, p.cost_value) {
                continue;
            }
            ac += p.cost_value as i32;
        }
    }
    if has_property(item, 0x14, 0)
        && let Some(p) = get_property(item, 0x14, 0)
        && live(item, &p)
        && !passive_above(item, p.kind, p.subtype, p.cost_value)
    {
        ac -= p.cost_value as i32;
    }
    if ac != 0 {
        let label = gui(e, 0x96c1)?;
        out.append_all(&[&label, COLON]);
        let line = format("%d\n", &[Arg::Int(ac)]);
        out.append_all(&[&line, NL]);
    }
    if b.item_type != 0xf {
        let mut dex = b.dex_bonus;
        let mut extra: i32 = 0;
        if has_property(item, 0x44, 0) {
            for p in &item.passive {
                if live(item, p) && p.kind == 0x44 {
                    extra += p.cost_value as i32;
                }
            }
        }
        dex = if dex == 0xff && extra != 0 { extra as u8 } else { (dex as i32).wrapping_add(extra) as u8 };
        if dex != 0xff {
            let label = gui(e, 0xa4a0)?;
            out.append_all(&[&label, b": +", dex.to_string().as_bytes(), NL2]);
        }
    }
    let mut s = Strings::default();
    if [2, 3, 4, 0xe, 0x11].iter().any(|&k| has_property(item, k, 0)) {
        for p in &item.passive {
            if !live(item, p) {
                continue;
            }
            if matches!(p.kind, 2..=4) && !passive_above(item, p.kind, p.subtype, p.cost_value) {
                property_strings(e, p.kind, p.subtype, p.cost_value, 0xff, &mut s, false)?;
                let vs = gui(e, 0x573)?;
                out.append_all(&[b"+", s.cost.bytes(), b" ", &vs, b" ", s.subtype.bytes(), NL2]);
            }
            if matches!(p.kind, 0xe | 0x11) && !passive_above(item, p.kind, p.subtype, p.cost_value) {
                property_strings(e, p.kind, p.subtype, p.cost_value, 0xff, &mut s, false)?;
                let vs = gui(e, 0x573)?;
                out.append_all(&[s.name.bytes(), COLON, s.cost.bytes(), b" ", &vs, b" ", s.subtype.bytes(), NL2]);
            }
        }
    }
    Ok(())
}

/// `CSWSItem::AddMiscellaneousProperties`: the CastSpell uses ("Single Use", "Uses:
/// unlimited" or "Uses: n/m"), the immunities, the saves, the skills, the blaster bolt
/// deflection, then one line per other property by type (abilities, bonus feats
/// vulnerabilities, ability penalties, Force resistance, the named-only properties
/// regeneration, the use restrictions).
pub fn miscellaneous<E: Examine + ?Sized>(e: &mut E, item: &Item, out: &mut Exo) -> Ans<()> {
    let mut s = Strings::default();
    let mut line = Exo::new();

    // CastSpell's uses, by cost value: the total (a variable kept from one property to the
    // next; cost values outside 1-18 leave it).
    let mut total: i32 = 0;
    if has_property(item, 0xa, 0) {
        for (i, p) in item.active.iter().enumerate() {
            if !live(item, p) || p.kind != 0xa {
                continue;
            }
            let v = p.cost_value as i32;
            if v == 1 {
                let text = gui(e, 0x30f)?;
                out.append_all(&[&text, NL2]);
                continue;
            }
            match v {
                2 => total = item.max_charges / 5,
                3 => total = item.max_charges / 4,
                4 => total = item.max_charges / 3,
                5 | 6 => total = item.max_charges,
                7 | 13 => total = 0,
                8 | 14..=18 => total = 1,
                9 => total = 2,
                10 => total = 3,
                11 => total = 4,
                12 => total = 5,
                _ => {}
            }
            let label = gui(e, 0xa3ab)?;
            out.append_all(&[&label, COLON]);
            if total == 0 {
                let text = gui(e, 0xa3ac)?;
                out.append_all(&[&text, NL2]);
            } else {
                let uses = property_uses(item, i as u8);
                line.assign(&format("%d/%d\n", &[Arg::Int(uses as i32), Arg::Int(total)]));
                out.append_all(&[line.bytes(), NL]);
            }
        }
    }

    // Immunity (type 24): "Name: A, B".
    let mut count = 0;
    if has_property(item, 0x18, 0) {
        for p in &item.passive {
            if !live(item, p) || p.kind != 0x18 {
                continue;
            }
            property_strings(e, p.kind, p.subtype, 0xffff, 0xff, &mut s, false)?;
            if count == 0 {
                out.append_all(&[s.name.bytes(), COLON]);
            }
            if count > 0 {
                out.append(b", ");
            }
            out.append(s.subtype.bytes());
            count += 1;
        }
        out.append(NL2);
    }

    // Saves: "Saves: Fortitude +1, Will -2" (ImprovedSavingThrows 26 and 27 plus, Reduced 33
    // and 34 minus: sscanf("%s -%d") of the cost text, which for "-1" stops before the number).
    count = 0;
    if [0x1a, 0x21, 0x1b, 0x22].iter().any(|&k| has_property(item, k, 0)) {
        let label = gui(e, 0xa3cf)?;
        out.append_all(&[&label, COLON]);
        for p in &item.passive {
            if !live(item, p) || passive_above(item, p.kind, p.subtype, p.cost_value) {
                continue;
            }
            property_strings(e, p.kind, p.subtype, p.cost_value, 0xff, &mut s, false)?;
            match p.kind {
                0x1a | 0x1b => {
                    if count > 0 {
                        out.append(b", ");
                    }
                    out.append_all(&[s.subtype.bytes(), b" +", s.cost.bytes()]);
                    count += 1;
                }
                0x21 | 0x22 => {
                    if count > 0 {
                        out.append(b", ");
                    }
                    let mut parsed = None;
                    let _ = scanned(s.cost.bytes(), Some(b'-'), &mut parsed);
                    if let Some(n) = parsed {
                        line.assign(&format("%d", &[Arg::Int(n.abs())]));
                        out.append_all(&[s.subtype.bytes(), b" -", line.bytes()]);
                    } else if let Ok(text) = std::str::from_utf8(s.cost.bytes())
                        && let Ok(n) = text.trim().parse::<i32>()
                    {
                        line.assign(&format("%d", &[Arg::Int(n.abs())]));
                        out.append_all(&[s.subtype.bytes(), b" -", line.bytes()]);
                    } else {
                        out.append_all(&[s.subtype.bytes(), b" ", s.cost.bytes()]);
                    }
                    count += 1;
                }
                _ => {}
            }
        }
        out.append(NL2);
    }

    // Skills: "Skills: Stealth +2, Awareness -1" (Skill 36, DecreasedSkill 21).
    count = 0;
    if has_property(item, 0x24, 0) || has_property(item, 0x15, 0) {
        let label = gui(e, 0xa3d0)?;
        out.append_all(&[&label, COLON]);
        for p in &item.passive {
            if !live(item, p) || passive_above(item, p.kind, p.subtype, p.cost_value) {
                continue;
            }
            property_strings(e, p.kind, p.subtype, p.cost_value, 0xff, &mut s, false)?;
            if p.kind != 0x15 && p.kind != 0x24 {
                continue;
            }
            if passive_above(item, p.kind, p.subtype, p.cost_value) {
                continue;
            }
            if count > 0 {
                out.append(b", ");
            }
            property_strings(e, p.kind, p.subtype, p.cost_value, 0xff, &mut s, false)?;
            out.append_all(&[s.subtype.bytes(), b" ", s.cost.bytes()]);
            count += 1;
        }
        out.append(NL2);
    }

    // Blaster bolt deflection (55 up, 56 down): the name up to its colon once, then the sum.
    if has_property(item, 0x37, 0) || has_property(item, 0x38, 0) {
        let mut shown = false;
        let mut sum: i32 = 0;
        for p in &item.passive {
            if !live(item, p) || (p.kind != 0x37 && p.kind != 0x38) {
                continue;
            }
            property_strings(e, p.kind, p.subtype, p.cost_value, 0xff, &mut s, false)?;
            if !shown {
                shown = true;
                if let Some(pos) = find(s.name.bytes(), b':') {
                    let left = s.name.bytes()[..pos].to_vec();
                    s.name.assign(&[&left[..], COLON].concat());
                    out.append_all(&[s.name.bytes(), b" "]);
                }
            }
            if p.kind == 0x37 {
                sum += p.cost_value as i32;
            } else {
                sum -= p.cost_value as i32;
            }
        }
        if sum > 0 {
            out.append(b"+");
        }
        out.append_all(&[sum.to_string().as_bytes(), NL2]);
    }

    // The rest, one line each, by type.
    for p in &item.passive {
        if !live(item, p) {
            continue;
        }
        let above = || passive_above(item, p.kind, p.subtype, p.cost_value);
        match p.kind {
            // Ability (0): "Subtype: cost".
            0 if !above() => {
                property_strings(e, p.kind, p.subtype, p.cost_value, 0xff, &mut s, false)?;
                out.append_all(&[s.subtype.bytes(), COLON, s.cost.bytes(), NL2]);
            }
            // BonusFeats (9): "Name: Feat".
            9 => {
                property_strings(e, p.kind, p.subtype, 0xffff, 0xff, &mut s, false)?;
                out.append_all(&[s.name.bytes(), COLON, s.subtype.bytes(), NL2]);
            }
            // Damage_Vulnerability (18): standard entries use cost table 22 with param 0xff;
            // only fall back to chance_duration_dc when a real param row is present and readable.
            18 if !above() => {
                if p.param_value != 0xff
                    && let Ok((chance, duration, _)) = chance_duration_dc(e, p.cost_value, p.param_value)
                {
                    property_strings(e, p.kind, p.subtype, 0xffff, 0xff, &mut s, false)?;
                    let seconds = gui(e, 0xbb06)?;
                    let chance_label = gui(e, 0x96ae)?;
                    line.assign(&format(
                        "%d%% %s, %d%s ",
                        &[Arg::Int(chance), Arg::Str(Some(&chance_label)), Arg::Int(duration.wrapping_mul(3)), Arg::Str(Some(&seconds))],
                    ));
                    let vs = gui(e, 0x573)?;
                    let label = gui(e, 0xa3aa)?;
                    out.append_all(&[&label, COLON, line.bytes(), &vs, b" ", s.subtype.bytes(), NL2]);
                } else {
                    property_strings(e, p.kind, p.subtype, p.cost_value, 0xff, &mut s, false)?;
                    let label = if s.name.bytes().is_empty() { gui(e, 0xa3aa)? } else { s.name.bytes().to_vec() };
                    if s.cost.bytes().is_empty() {
                        out.append_all(&[&label, COLON, s.subtype.bytes(), NL2]);
                    } else {
                        out.append_all(&[&label, COLON, s.subtype.bytes(), b" ", s.cost.bytes(), NL2]);
                    }
                }
            }
            // DecreaseAbilityScore (19): "Subtype: cost".
            19 if !above() => {
                property_strings(e, p.kind, p.subtype, p.cost_value, 0xff, &mut s, false)?;
                out.append_all(&[s.subtype.bytes(), COLON, s.cost.bytes(), NL2]);
            }
            // ImprovedMagicResist (25): "Force Resist: +n", n sscanf("%s %d") of "Bonus 10".
            25 if !above() => {
                property_strings(e, p.kind, p.subtype, p.cost_value, 0xff, &mut s, false)?;
                let mut parsed = None;
                let _ = scanned(s.cost.bytes(), None, &mut parsed);
                let label = gui(e, 0xa3ca)?;
                if let Some(n) = parsed {
                    line.assign(&format("%d", &[Arg::Int(n)]));
                    out.append_all(&[&label, b": +", line.bytes(), NL2]);
                } else {
                    out.append_all(&[&label, COLON, s.cost.bytes(), NL2]);
                }
            }
            // Light (29), True_Seeing (47), Freedom_of_Movement (50): the name.
            29 | 47 | 50 => {
                property_strings(e, p.kind, 0xffff, 0xffff, 0xff, &mut s, false)?;
                out.append_all(&[s.name.bytes(), NL2]);
            }
            // Regeneration (35), Regeneration_Force_Points (54): "Name: cost".
            35 | 54 if !above() => {
                property_strings(e, p.kind, p.subtype, p.cost_value, 0xff, &mut s, false)?;
                out.append_all(&[s.name.bytes(), COLON, s.cost.bytes(), NL2]);
            }
            // UseLimitationAlignmentGroup (43), UseLimitationClass (44): "Restricted to: X".
            43 | 44 => {
                property_strings(e, p.kind, p.subtype, 0xffff, 0xff, &mut s, false)?;
                let label = gui(e, 0xa3ce)?;
                out.append_all(&[&label, COLON, s.subtype.bytes(), NL2]);
            }
            _ => {}
        }
    }
    Ok(())
}

/// The item types that show no property lines (ItemType 6, 46 and 49).
fn no_property_lines(item_type: u8) -> bool {
    matches!(item_type, 0x2e | 6 | 0x31)
}

/// The property part of : each writer in its order onto one string.
pub fn property_text<E: Examine + ?Sized>(e: &mut E, item: &Item) -> Ans<Exo> {
    let mut out = Exo::new();
    let b = base(e, item)?;
    if no_property_lines(b.item_type) {
        return Ok(out);
    }
    attributes_required(e, item, &mut out)?;
    feats_required(e, item, &mut out)?;
    gender_required(e, item, &mut out)?;
    race_required(e, item, &mut out)?;
    useable_by(e, item, &mut out)?;
    cannot_equip(e, item, &mut out)?;
    if b.weapon_type != 0 || item.base == 0x2d {
        damage(e, item, &mut out)?;
        range(e, item, &mut out)?;
        if item.base != 0x2d {
            critical_threat(e, item, &mut out)?;
        }
        on_hit(e, item, &mut out)?;
        balanced(e, item, &mut out)?;
    }
    attack_modifiers(e, item, &mut out)?;
    defense(e, item, &mut out)?;
    miscellaneous(e, item, &mut out)?;
    Ok(out)
}

/// The description part of : the identified description, or "No Description
/// Set" (GUI string 32172) when it is empty.
pub fn description_text<E: Examine + ?Sized>(e: &mut E) -> Ans<Vec<u8>> {
    let text = e.description()?;
    if text.is_empty() { gui(e, 0x7dac) } else { Ok(text) }
}

/// : the property lines and the description, as the out string is
/// constructed (the copy constructor: a buffer of the text plus its NUL, or null and 0 for an
/// empty text).
pub fn examine<E: Examine + ?Sized>(e: &mut E, item: &Item) -> Ans<Vec<u8>> {
    let props = property_text(e, item)?;
    let description = description_text(e)?;
    Ok([props.bytes(), &description[..]].concat())
}

/// The writers by their address, for the adapters' tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writer {
    AttributesRequired,
    FeatsRequired,
    GenderRequired,
    RaceRequired,
    UseableBy,
    CannotEquip,
    Damage,
    Range,
    CriticalThreat,
    OnHit,
    Balanced,
    AttackModifiers,
    Defense,
    Miscellaneous,
}

impl Writer {
    /// Runs the writer onto `out`.
    pub fn run<E: Examine + ?Sized>(self, e: &mut E, item: &Item, out: &mut Exo) -> Ans<()> {
        match self {
            Writer::AttributesRequired => attributes_required(e, item, out),
            Writer::FeatsRequired => feats_required(e, item, out),
            Writer::GenderRequired => gender_required(e, item, out),
            Writer::RaceRequired => race_required(e, item, out),
            Writer::UseableBy => useable_by(e, item, out),
            Writer::CannotEquip => cannot_equip(e, item, out),
            Writer::Damage => damage(e, item, out),
            Writer::Range => range(e, item, out),
            Writer::CriticalThreat => critical_threat(e, item, out),
            Writer::OnHit => on_hit(e, item, out),
            Writer::Balanced => balanced(e, item, out),
            Writer::AttackModifiers => attack_modifiers(e, item, out),
            Writer::Defense => defense(e, item, out),
            Writer::Miscellaneous => miscellaneous(e, item, out),
        }
    }
}

#[cfg(test)]
mod regression_tests {
    use super::*;

    struct StubExamine;
    impl Examine for StubExamine {
        fn base_item(&mut self, _: i32) -> Ans<Option<Base>> {
            Ok(Some(Base::default()))
        }
        fn int(&mut self, table: Table<'_>, _row: i32, column: &str) -> Ans<(Option<i32>, bool)> {
            let v = match (table, column) {
                (Table::Rules(Rules::ItemPropDef), "GameStrRef") => Some(100),
                (Table::Rules(Rules::ItemPropDef), "CostTableResRef") => Some(1),
                (Table::Loaded(_), "Name") => Some(200),
                (Table::Cost(_), "Name") => Some(201),
                _ => None,
            };
            Ok((v, v.is_some()))
        }
        fn string(&mut self, table: Table<'_>, _row: i32, column: &str) -> Ans<(Vec<u8>, bool)> {
            match (table, column) {
                (Table::Rules(Rules::ItemPropDef), "SubTypeResRef") => Ok((b"sub".to_vec(), true)),
                (Table::Cost(_), "Cost") => Ok((b"-1".to_vec(), true)),
                _ => Ok((Vec::new(), false)),
            }
        }
        fn load(&mut self, _: &[u8]) -> Ans<bool> { Ok(true) }
        fn gui_string(&mut self, _: u32) -> Ans<Vec<u8>> { Ok(b"Gui".to_vec()) }
        fn simple_string(&mut self, id: u32) -> Ans<Vec<u8>> {
            Ok(match id {
                100 => b"Reduced Saves".to_vec(),
                200 => b"Cold".to_vec(),
                201 => b"-1".to_vec(),
                _ => b"Text".to_vec(),
            })
        }
        fn player_name(&mut self) -> Ans<Option<Vec<u8>>> { Ok(Some(b"Exile".to_vec())) }
        fn party_npc(&mut self, _: i32) -> Ans<Option<i32>> { Ok(None) }
        fn description(&mut self) -> Ans<Vec<u8>> { Ok(b"Desc".to_vec()) }
    }

    #[test]
    fn reduced_saves_and_damage_vulnerability_format_without_declining() {
        let item = Item {
            base: 1,
            active: vec![],
            passive: vec![
                Property { kind: 0x21, subtype: 0, cost_table: 1, cost_value: 1, param: 0xff, param_value: 0xff, upgrade: 0xff, useable: 1, uses_per_day: 0 },
                Property { kind: 18, subtype: 0, cost_table: 1, cost_value: 1, param: 0xff, param_value: 0xff, upgrade: 0xff, useable: 1, uses_per_day: 0 },
            ],
            upgrades: 0,
            stack: 1,
            charges: 0,
            max_charges: 0,
        };
        let mut e = StubExamine;
        let out = examine(&mut e, &item).expect("examine must not return Err(Decline)");
        assert!(!out.is_empty());
    }
}
