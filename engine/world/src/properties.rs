use crate::gff::{Reader, Reads};

/// A property as the item keeps it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemProperty {
    pub kind: u16,
    pub subtype: u16,
    pub cost_table: u8,
    pub cost_value: u16,
    pub param1: u8,
    pub param1_value: u8,
    pub chance: u8,
    pub useable: u32,
    pub uses_per_day: u8,
    pub upgrade_type: u8,
    pub prop_upgrade: u16,
}

impl ItemProperty {
    /// The 0x1c-byte record the game keeps (the layout above; the padding bytes 0).
    pub fn to_raw(&self) -> [u8; 0x1c] {
        let mut b = [0u8; 0x1c];
        b[0..2].copy_from_slice(&self.kind.to_le_bytes());
        b[2..4].copy_from_slice(&self.subtype.to_le_bytes());
        b[4] = self.cost_table;
        b[6..8].copy_from_slice(&self.cost_value.to_le_bytes());
        b[8] = self.param1;
        b[9] = self.param1_value;
        b[10] = self.chance;
        b[0xc..0x10].copy_from_slice(&self.useable.to_le_bytes());
        b[0x10] = self.uses_per_day;
        b[0x11] = self.upgrade_type;
        b[0x12..0x14].copy_from_slice(&self.prop_upgrade.to_le_bytes());
        b
    }

    /// The property a 0x1c-byte record holds.
    pub fn from_raw(b: &[u8; 0x1c]) -> ItemProperty {
        let w = |at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
        ItemProperty {
            kind: w(0),
            subtype: w(2),
            cost_table: b[4],
            cost_value: w(6),
            param1: b[8],
            param1_value: b[9],
            chance: b[10],
            useable: u32::from_le_bytes([b[0xc], b[0xd], b[0xe], b[0xf]]),
            uses_per_day: b[0x10],
            upgrade_type: b[0x11],
            prop_upgrade: w(0x12),
        }
    }
}

/// : the property types kept in the active list.
pub fn is_active(kind: u16) -> bool {
    matches!(kind, 10 | 0x25 | 0x2e | 0x35)
}

/// One PropertiesList entry over a fresh property (the fields read only when found are left
/// at the new property's 0; Useable defaults to 1 for an active property, 0 for the others).
fn read<R: Reader + ?Sized>(r: &R, e: u32, active: bool) -> ItemProperty {
    let mut p = ItemProperty::default();
    let (found, kind) = r.word(e, "PropertyName", 0);
    if found {
        p.kind = kind;
    }
    if let (true, v) = r.word(e, "Subtype", 0) {
        p.subtype = v;
    }
    if let (true, v) = r.byte(e, "CostTable", 0) {
        p.cost_table = v;
    }
    if let (true, v) = r.word(e, "CostValue", 0) {
        p.cost_value = v;
    }
    if let (true, v) = r.byte(e, "Param1", 0) {
        p.param1 = v;
    }
    if let (true, v) = r.byte(e, "Param1Value", 0) {
        p.param1_value = v;
    }
    if let (true, v) = r.byte(e, "ChanceAppear", 0) {
        p.chance = v;
    }
    p.useable = r.byte(e, "Useable", active as u8).1 as u32;
    p.uses_per_day = r.byte(e, "UsesPerDay", 0xff).1;
    p.upgrade_type = r.byte(e, "UpgradeType", 0xff).1;
    p.prop_upgrade = r.word(e, "PropUpgrade", 0xff).1;
    p
}

/// The two lists from PropertiesList (entries without fields are skipped).
pub fn load_properties<R: Reader + ?Sized>(r: &R, s: u32) -> [Vec<ItemProperty>; 2] {
    let mut lists: [Vec<ItemProperty>; 2] = Default::default();
    let Some(list) = r.list(s, b"PropertiesList") else { return lists };
    let count = r.list_count(&list);
    for i in 0..count {
        let Some(e) = r.list_element(&list, i).filter(|&e| r.field_count(e) != 0) else { continue };
        let kind = r.word(e, "PropertyName", 0).1;
        let active = is_active(kind);
        lists[if active { 0 } else { 1 }].push(read(r, e, active));
    }
    // : an active type-10 property's uses per day by its cost value, when they
    // were unlimited (0xff); it's useable.
    for p in &mut lists[0] {
        if p.kind == 10 && p.uses_per_day == 0xff {
            if let Some(uses) = match p.cost_value {
                8 => Some(1),
                9 => Some(2),
                10 => Some(3),
                11 => Some(4),
                12 => Some(5),
                _ => None,
            } {
                p.uses_per_day = uses;
            }
            p.useable = 1;
        }
    }
    lists
}
