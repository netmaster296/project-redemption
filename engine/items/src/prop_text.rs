//! The property text of the upgrade screens: what
//! the workbench shows for an upgrade item or a slot's fitted upgrade. Four of the game's
//! functions, each standalone with its order of reads, its separators and its quirks, over the
//! examine text's readers ([`Examine`]: itempropdef.2da and the IPRP tables, the GUI strings):
//!
//! Strings are [`Exo`]s: the text as the game's CExoString holds it, null for an empty one.

use crate::examine::{self, Ans, Decline, Examine, Exo, Item, Property, Rules, Strings, Table};

/// The GUI strings these functions read.
pub mod gui {
    /// The heading puts over the lines.
    pub const HEADING: u32 = 0x609;
    /// Enhancement's two halves: the attack and the damage part.
    pub const ENHANCEMENT_ATTACK: u32 = 0x177;
    pub const ENHANCEMENT_DAMAGE: u32 = 0x7a99;
    /// Damage (11)'s physical subtypes 0-2.
    pub const PHYSICAL: u32 = 0x9698;
}

/// itempropdef.2da's row of Enhancement (the attack and damage bonus).
const ENHANCEMENT: u16 = 5;
/// itempropdef.2da's row of Damage.
const DAMAGE: u16 = 11;
/// writes this many lines at most.
const SLOT_LINES: usize = 5;

/// A GetINTEntry into a variable that may not have been written yet (None: not written).
fn int_into<E: Examine + ?Sized>(e: &mut E, table: Table<'_>, row: i32, column: &str, into: &mut Option<i32>) -> Ans<bool> {
    let (value, found) = e.int(table, row, column)?;
    if value.is_some() {
        *into = value;
    }
    Ok(found)
}

/// A GetINTEntry into a variable that was set first.
fn int_or<E: Examine + ?Sized>(e: &mut E, table: Table<'_>, row: i32, column: &str, into: &mut i32) -> Ans<bool> {
    let (value, found) = e.int(table, row, column)?;
    if let Some(v) = value {
        *into = v;
    }
    Ok(found)
}

/// `out = out + " " + GetGUIString(strref)` (one assignment).
fn space_gui<E: Examine + ?Sized>(e: &mut E, out: &mut Exo, strref: i32) -> Ans<()> {
    let text = e.gui_string(strref as u32)?;
    out.append_all(&[b" ", &text]);
    Ok(())
}

/// : the property's line, which the
/// caller adds to its list (None: the function returns without adding one - no Name for the
/// type in itempropdef.2da, or a subtype table that doesn't load). In order:
/// - itempropdef.2da's Name (the strref, -1 when the cell doesn't store), SubTypeResRef (a
/// subtype table), CostTableResRef (the cost table's index, 0 when it doesn't store) and
/// Param1ResRef (the param table's index, -1)
/// - the line is the Name's GUI string, and ":" when there is a subtype table, a param table or
/// a cost table
/// - with a subtype table (`new C2DA`, loaded): its Name at the subtype, its CostTableResRef
/// (when found and not 0, the cost table) and Param1ResRef (when found, the param table)
/// " " and the subtype's name (Damage's subtypes 0-2: GUI 38552) and "," when a cost or param
/// part follows
/// - with a cost table: " " and its Name at the cost value, "," when a param part follows
/// - with a param table: " " and its Name at the param value.
pub fn property_line<E: Examine + ?Sized>(e: &mut E, kind: u16, subtype: u16, cost_value: u16, param_value: u8) -> Ans<Option<Exo>> {
    let defs = Table::Rules(Rules::ItemPropDef);
    let row = kind as i32;
    let mut name = -1;
    if !int_or(e, defs, row, "Name", &mut name)? {
        return Ok(None);
    }
    let (resref, has_subtype) = e.string(defs, row, "SubTypeResRef")?;
    let mut cost_index = 0;
    int_or(e, defs, row, "CostTableResRef", &mut cost_index)?;
    let mut param_index = -1;
    let mut has_param = int_or(e, defs, row, "Param1ResRef", &mut param_index)?;
    let mut out = Exo::new();
    let text = e.gui_string(name as u32)?;
    out.assign(&text);
    if has_subtype || has_param || cost_index != 0 {
        out.append(b":");
    }
    if has_subtype {
        if !e.load(&resref)? {
            return Ok(None);
        }
        let table = Table::Loaded(&resref);
        let mut sub_name = -1;
        int_or(e, table, subtype as i32, "Name", &mut sub_name)?;
        // One stack variable (nothing initialises it) for the two indexes.
        let mut index: Option<i32> = None;
        if int_into(e, table, subtype as i32, "CostTableResRef", &mut index)? {
            let v = index.ok_or(Decline("a value the game never wrote"))?;
            if v != 0 {
                cost_index = v;
            }
        }
        if int_into(e, table, subtype as i32, "Param1ResRef", &mut index)? {
            has_param = true;
            param_index = index.ok_or(Decline("a value the game never wrote"))?;
        }
        let strref = if kind == DAMAGE && subtype <= 2 { gui::PHYSICAL as i32 } else { sub_name };
        space_gui(e, &mut out, strref)?;
        if has_param || cost_index != 0 {
            out.append(b",");
        }
    }
    if cost_index != 0 {
        let mut value_name = -1;
        int_or(e, Table::Cost(cost_index as u8), cost_value as i32, "Name", &mut value_name)?;
        space_gui(e, &mut out, value_name)?;
        if has_param {
            out.append(b",");
        }
    }
    if has_param {
        let mut value_name = -1;
        int_or(e, Table::Param(param_index as u8), param_value as i32, "Name", &mut value_name)?;
        space_gui(e, &mut out, value_name)?;
    }
    Ok(Some(out))
}

/// Enhancement's line in : GUI 375, " +", the cost value, ", ", GUI 31385, " +"
/// the cost value (one assignment); a cost value of 0 leaves the line empty (null).
fn enhancement_line<E: Examine + ?Sized>(e: &mut E, cost_value: u16) -> Ans<Exo> {
    let mut line = Exo::new();
    if cost_value as i32 > 0 {
        let number = cost_value.to_string().into_bytes();
        let damage = e.gui_string(gui::ENHANCEMENT_DAMAGE)?;
        let attack = e.gui_string(gui::ENHANCEMENT_ATTACK)?;
        line.append_all(&[&attack, b" +", &number, b", ", &damage, b" +", &number]);
    }
    Ok(line)
}

/// `CExoString::operator<` on two of the lines: both there, strcmp below 0; else
/// `a` is below `b` only when `b` is there and doesn't start with a NUL.
pub fn less(a: &Exo, b: &Exo) -> bool {
    match (&a.text, &b.text) {
        (Some(x), Some(y)) => x < y,
        _ => b.text.as_ref().is_some_and(|y| y.first().is_some_and(|&c| c != 0)),
    }
}

/// : nothing for an empty list; else `out` = GUI 1545 + ":\n", then
/// until the list is empty the smallest line (the first of equals: each later one replaces it
/// only when below it) goes onto `out` with "\n" and leaves the list (the list's
/// DelIndex: the count drops, the later lines move down).
pub fn join_lines<E: Examine + ?Sized>(e: &mut E, mut lines: Vec<Exo>, out: &mut Exo) -> Ans<()> {
    if lines.is_empty() {
        return Ok(());
    }
    let heading = e.gui_string(gui::HEADING)?;
    let mut text = heading;
    text.extend_from_slice(b":\n");
    out.assign(&text);
    while !lines.is_empty() {
        let mut smallest = 0;
        for i in 1..lines.len() {
            if less(&lines[i], &lines[smallest]) {
                smallest = i;
            }
        }
        let line = lines.remove(smallest);
        out.append_all(&[line.bytes(), b"\n"]);
    }
    Ok(())
}

/// : every usable, then passive, property whose UpgradeType is
/// `upgrade` (the live test isn't made) gives a line - Enhancement its own, any other
/// - and makes the text; null when no property gave a line. (The
/// upgrade screen calls it with an upgrade item and its slot's type.)
pub fn upgrade_text<E: Examine + ?Sized>(e: &mut E, item: &Item, upgrade: u8) -> Ans<Exo> {
    let mut lines = Vec::new();
    for list in [&item.active, &item.passive] {
        for p in list.iter() {
            if p.upgrade != upgrade {
                continue;
            }
            if p.kind == ENHANCEMENT {
                lines.push(enhancement_line(e, p.cost_value)?);
            } else if let Some(line) = property_line(e, p.kind, p.subtype, p.cost_value, p.param_value)? {
                lines.push(line);
            }
        }
    }
    let mut out = Exo::new();
    join_lines(e, lines, &mut out)?;
    Ok(out)
}

/// A string GetPropertyStrings may have filled is empty: a null buffer or a first NUL.
fn empty(s: &Exo) -> bool {
    s.text.as_ref().is_none_or(|t| t.first().is_none_or(|&c| c == 0))
}

/// One passive property's part of text onto `out`; whether it wrote a line.
fn slot_part<E: Examine + ?Sized>(e: &mut E, p: &Property, out: &mut Exo) -> Ans<bool> {
    let mut s = Strings::default();
    examine::property_strings(e, p.kind, p.subtype, p.cost_value, 0xff, &mut s, true)?;
    let (n, c, st) = (&s.name, &s.cost, &s.subtype);
    if !empty(n) {
        out.append(n.bytes());
    }
    if !empty(c) && !empty(n) {
        if n.bytes().last() == Some(&b'+') {
            out.append(c.bytes());
        } else {
            out.append_all(&[b": ", c.bytes()]);
        }
    }
    if !empty(c) && empty(n) {
        out.append(c.bytes());
    }
    if !empty(n) && !empty(c) && !empty(st) {
        out.append_all(&[b", ", st.bytes()]);
    }
    if !empty(n) && empty(c) && !empty(st) {
        out.append_all(&[b": ", st.bytes()]);
    }
    if empty(n) && !empty(c) && !empty(st) {
        out.append_all(&[b" ", st.bytes()]);
    }
    if empty(n) && empty(c) && !empty(st) {
        out.append(st.bytes());
    }
    if !empty(n) || !empty(c) || !empty(st) {
        out.append(b"\n");
        return Ok(true);
    }
    Ok(false)
}

/// : the passive properties in list order (no live test), until five of them
/// have written a line: each one's GetPropertyStrings (no param value: 0xff; the short names
/// flag 1) into fresh strings, then [`slot_part`]'s pieces onto one string; `out` is a copy of
/// it (null when nothing was written).
pub fn slot_text<E: Examine + ?Sized>(e: &mut E, item: &Item) -> Ans<Exo> {
    let mut out = Exo::new();
    let mut lines = 0;
    for p in &item.passive {
        if lines >= SLOT_LINES {
            break;
        }
        if slot_part(e, p, &mut out)? {
            lines += 1;
        }
    }
    Ok(out)
}
