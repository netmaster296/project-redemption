use std::collections::HashMap;

use super::*;

/// One appearance row's cells by column name (absent: not found, the value stored 0).
#[derive(Default)]
struct Mock {
    row: u16,
    ints: HashMap<&'static str, Option<i32>>,
    floats: HashMap<&'static str, f32>,
    model: Vec<u8>,
    pathing: HashMap<usize, u32>,
    disguised: u32,
    stats_appearance: u16,
    kept: u16,
    area: u32,
    safe: Option<[f32; 3]>,
    portraits: Option<HashMap<&'static str, Vec<u8>>>,
    portrait: [u8; 16],
    portrait_id: u16,
    good_evil: i16,
    slots: HashMap<u32, u32>,
    worn: [u32; 4],
    calls: Vec<String>,
}

impl Mock {
    fn row() -> Mock {
        let mut m = Mock { row: 6, ..Mock::default() };
        m.ints = HashMap::from([("haslegs", Some(1)), ("hasarms", Some(1)), ("DisableInjuredAnim", Some(0)), ("SIZECATEGORY", Some(3))]);
        m.floats = HashMap::from([("weaponscale", 1.25), ("PREFATCKDIST", 0.8)]);
        m.model = b"B".to_vec();
        m
    }
}

impl Looks for Mock {
    fn appearance_row(&mut self) -> Answer<u16> {
        Ok(self.row)
    }
    fn appearance_int(&mut self, _row: u16, column: &str) -> Answer<(Option<i32>, bool)> {
        Ok(self.ints.get(column).map_or((Some(0), false), |&v| (v, v.is_some())))
    }
    fn appearance_int_at(&mut self, row: u16, column: Column) -> Answer<(Option<i32>, bool)> {
        self.appearance_int(row, column.name())
    }
    fn appearance_float(&mut self, _row: u16, column: &str) -> Answer<(f32, bool)> {
        Ok(self.floats.get(column).map_or((0.0, false), |&v| (v, true)))
    }
    fn appearance_float_at(&mut self, row: u16, column: Column) -> Answer<(f32, bool)> {
        self.appearance_float(row, column.name())
    }
    fn appearance_string_at(&mut self, _row: u16, column: Column) -> Answer<Vec<u8>> {
        assert_eq!(column, Column::ModelType);
        Ok(self.model.clone())
    }
    fn set_field(&mut self, field: Field, value: u32) -> Answer<()> {
        self.calls.push(format!("+{:#x} = {value:#x}", field.offset()));
        Ok(())
    }
    fn set_model_type(&mut self, text: &[u8]) -> Answer<()> {
        self.calls.push(format!("= {:?}", String::from_utf8_lossy(text)));
        Ok(())
    }
    fn set_movement_rate(&mut self, rate: u32) -> Answer<()> {
        self.calls.push(format!("SetMovementRate {rate}"));
        Ok(())
    }
    fn set_pathing(&mut self, field: Pathing, bits: u32) -> Answer<()> {
        self.pathing.insert(field.offset(), bits);
        self.calls.push(format!("pathing +{:#x} = {}", field.offset(), f32::from_bits(bits)));
        Ok(())
    }
    fn pathing(&mut self, field: Pathing) -> Answer<u32> {
        Ok(self.pathing.get(&field.offset()).copied().unwrap_or(0))
    }
    fn compute_step_tolerance(&mut self) -> Answer<()> {
        self.calls.push("ComputeStepTolerance".into());
        Ok(())
    }
    fn disguised(&mut self) -> Answer<u32> {
        Ok(self.disguised)
    }
    fn set_disguised(&mut self, value: u32) -> Answer<()> {
        self.disguised = value;
        self.calls.push(format!("= {value}"));
        Ok(())
    }
    fn stats_appearance(&mut self) -> Answer<u16> {
        Ok(self.stats_appearance)
    }
    fn set_stats_appearance(&mut self, value: u16) -> Answer<()> {
        self.stats_appearance = value;
        self.calls.push(format!("stats = {value}"));
        Ok(())
    }
    fn kept_appearance(&mut self) -> Answer<u16> {
        Ok(self.kept)
    }
    fn set_kept_appearance(&mut self, value: u16) -> Answer<()> {
        self.kept = value;
        self.calls.push(format!("= {value}"));
        Ok(())
    }
    fn set_appearance_row(&mut self, value: u16) -> Answer<()> {
        self.row = value;
        self.calls.push(format!("= {value}"));
        Ok(())
    }
    fn area(&mut self) -> Answer<u32> {
        Ok(self.area)
    }
    fn safe_location(&mut self, _area: u32) -> Answer<Option<[f32; 3]>> {
        Ok(self.safe)
    }
    fn set_position(&mut self, at: [f32; 3], a: u32, b: u32, c: u32) -> Answer<()> {
        self.calls.push(format!("SetPosition {at:?} {a} {b} {c}"));
        Ok(())
    }
    fn has_portraits(&mut self) -> Answer<bool> {
        Ok(self.portraits.is_some())
    }
    fn portrait_entry(&mut self, _row: u16, column: &str) -> Answer<(Vec<u8>, bool)> {
        let text = self.portraits.as_ref().and_then(|p| p.get(column)).cloned().unwrap_or_default();
        let found = !text.is_empty();
        Ok((text, found))
    }
    fn set_portrait(&mut self, resref: [u8; 16]) -> Answer<()> {
        self.calls.push(format!("SetPortrait {:?}", String::from_utf8_lossy(&crate::object::resref_text(&resref))));
        Ok(())
    }
    fn portrait(&mut self) -> Answer<[u8; 16]> {
        Ok(self.portrait)
    }
    fn portrait_id(&mut self) -> Answer<u16> {
        Ok(self.portrait_id)
    }
    fn set_portrait_id_field(&mut self, id: u16) -> Answer<()> {
        self.calls.push(format!("= {id:#x}"));
        Ok(())
    }
    fn good_evil(&mut self) -> Answer<i16> {
        Ok(self.good_evil)
    }
    fn item_in_slot(&mut self, slot: u32) -> Answer<Option<u32>> {
        Ok(self.slots.get(&slot).copied())
    }
    fn worn_ids(&mut self) -> Answer<[u32; 4]> {
        Ok(self.worn)
    }
    fn set_worn_ids(&mut self, ids: [u32; 4]) -> Answer<()> {
        self.worn = ids;
        self.calls.push(format!("worn {ids:x?}"));
        Ok(())
    }
}

#[test]
fn update_appearance_dependant_info_writes_in_order() {
    let mut m = Mock::row();
    update_appearance_dependant_info(&mut m, 1).unwrap();
    assert_eq!(
        m.calls,
        [
            "= 0x1",
            "= 0x1",
            "= 0x0",
            "= 0x3",
            "= \"B\"",
            "= 0x3fa00000",
            "SetMovementRate 7",
            "= 0x3f4ccccd",
            "= 0x1",
        ]
    );
    // Without the movement flag no SetMovementRate; weaponscale not found is 1.0; PREFATCKDIST
    // not found is what the read stored (0 here).
    let mut m = Mock::row();
    m.floats.clear();
    update_appearance_dependant_info(&mut m, 0).unwrap();
    assert!(!m.calls.iter().any(|c| c.starts_with("SetMovementRate")));
    assert!(m.calls.contains(&"= 0x3f800000".to_string()));
    assert!(m.calls.contains(&"= 0x0".to_string()));
}

#[test]
fn hasarms_shares_haslegs_local() {
    // Both reads store into: a hasarms read that stores nothing leaves haslegs' value.
    let mut m = Mock::row();
    m.ints.insert("haslegs", Some(7));
    m.ints.insert("hasarms", None);
    update_appearance_dependant_info(&mut m, 0).unwrap();
    assert_eq!(&m.calls[..2], ["= 0x7", "= 0x7"]);
    // haslegs' own local had nothing before it: Left.
    let mut m = Mock::row();
    m.ints.insert("haslegs", None);
    assert!(update_appearance_dependant_info(&mut m, 0).is_err());
}

#[test]
fn the_pathing_sizes_and_their_defaults() {
    // : PERSPACE found is the value, else 0.6, ComputeStepTolerance either
    // way; CREPERSPACE is what the read stored; CAMERASPACE else +8; hitdist else 0.5; HEIGHT else 1.
    let mut m = Mock::row();
    m.floats = HashMap::from([("PERSPACE", 0.3), ("CREPERSPACE", 0.45), ("CAMERASPACE", 0.7), ("hitdist", 1.5), ("HEIGHT", 2.0)]);
    update_pathing_sizes(&mut m).unwrap();
    assert_eq!(
        m.calls,
        ["pathing = 0.3", "ComputeStepTolerance", "pathing = 0.45", "pathing = 0.7", "pathing = 1.5", "pathing = 2"]
    );
    let mut m = Mock::row();
    m.floats = HashMap::from([("CREPERSPACE", 0.45)]);
    update_pathing_sizes(&mut m).unwrap();
    assert_eq!(
        m.calls,
        ["pathing = 0.6", "ComputeStepTolerance", "pathing = 0.45", "pathing = 0.45", "pathing = 0.5", "pathing = 1"]
    );
}

#[test]
fn the_disguise_keeps_the_old_appearance_and_finds_a_safe_place() {
    let mut m = Mock::row();
    m.stats_appearance = 6;
    m.area = 0xa000;
    m.safe = Some([1.0, 2.0, 0.0]);
    assert_eq!(set_disguise(&mut m, 0x40, 0, 0).unwrap(), 1);
    assert_eq!(&m.calls[..4], ["= 6", "stats = 64", "= 64", "= 1"]);
    assert_eq!(m.calls[4], "pathing = 0.6");
    assert!(m.calls.contains(&"SetMovementRate 7".to_string()));
    assert_eq!(m.calls.last().unwrap(), "SetPosition [1.0, 2.0, 0.0] 1 1 0");
    // Disguised already: 0 and nothing.
    let mut m = Mock::row();
    m.disguised = 1;
    assert_eq!(set_disguise(&mut m, 0x40, 0, 0).unwrap(), 0);
    assert!(m.calls.is_empty());
    // `keep` set: the new appearance everywhere and = 0; loading: no safe place.
    let mut m = Mock::row();
    m.stats_appearance = 6;
    m.area = 0xa000;
    m.safe = Some([1.0; 3]);
    set_disguise(&mut m, 0x40, 1, 1).unwrap();
    assert_eq!(&m.calls[..4], ["stats = 64", "= 64", "= 64", "= 0"]);
    assert!(!m.calls.iter().any(|c| c.starts_with("SetPosition")));
}

#[test]
fn removing_the_disguise_puts_the_kept_appearance_back() {
    let mut m = Mock::row();
    m.disguised = 1;
    m.kept = 6;
    m.area = 0xa000;
    assert_eq!(remove_disguise(&mut m).unwrap(), 1);
    assert_eq!(&m.calls[..2], ["stats = 6", "= 6"]);
    assert_eq!(m.calls.last().unwrap(), "= 0", "no safe place found: no SetPosition");
    let mut m = Mock::row();
    assert_eq!(remove_disguise(&mut m).unwrap(), 1);
    assert!(m.calls.is_empty());
}

#[test]
fn the_creatures_portrait_id_takes_base_resref_without_a_prefix() {
    // : operator= of the read string onto itself
    // 0xfffe and up: CResRef("").
    let mut m = Mock { portraits: Some(HashMap::from([("BaseResRef", b"PO_pfhc01".to_vec())])), ..Mock::default() };
    set_portrait_id(&mut m, 12).unwrap();
    set_portrait_id(&mut m, 0xfffe).unwrap();
    assert_eq!(m.calls, ["SetPortrait \"po_pfhc01\"", "= 0xc", "SetPortrait \"\"", "= 0xfffe"]);
}

#[test]
fn the_alignment_portrait() {
    // Signed compares 10, 20, 30, 40; above 40, no table or no cell: the
    // virtual GetPortrait.
    assert_eq!([-5, 10, 11, 20, 30, 31, 40, 41, 100].map(alignment_column), [
        Some("BaseResRefVVVE"),
        Some("BaseResRefVVVE"),
        Some("BaseResRefVVE"),
        Some("BaseResRefVVE"),
        Some("BaseResRefVE"),
        Some("BaseResRefE"),
        Some("BaseResRefE"),
        None,
        None
    ]);
    let own = crate::object::resref_of_text(b"po_own");
    let mut m = Mock { portrait: own, good_evil: 25, portraits: Some(HashMap::from([("BaseResRefVE", b"PO_Dark".to_vec())])), ..Mock::default() };
    assert_eq!(alignment_portrait(&mut m).unwrap(), crate::object::resref_of_text(b"po_dark"));
    m.good_evil = 5;
    assert_eq!(alignment_portrait(&mut m).unwrap(), own, "no VVVE cell");
    m.portraits = None;
    m.good_evil = 25;
    assert_eq!(alignment_portrait(&mut m).unwrap(), own, "no table");
}

#[test]
fn the_worn_ids_are_written_only_when_one_changed() {
    let mut m = Mock { slots: HashMap::from([(0x10, 5), (1, 9)]), worn: [0x7f00_0000, 5, 0x7f00_0000, 9], ..Mock::default() };
    update_worn_ids(&mut m).unwrap();
    assert!(m.calls.is_empty());
    m.slots.insert(2, 7);
    update_worn_ids(&mut m).unwrap();
    assert_eq!(m.calls, ["worn [7f000000, 5, 7, 9]"]);
}
