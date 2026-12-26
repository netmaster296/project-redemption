//! 2DA references: the KOTOR II row standing for a KOTOR I row.
//!
//! KOTOR II loads its 2DAs once at startup (override/, then the BIFs), so a module can't bring
//! its own; a KOTOR I row is found in KOTOR II's table by its key, or appended to a copy of
//! KOTOR II's table that goes in override/. Never by number alone: soundset.2da row 20 is
//! KOTOR I's `Kinrath` and KOTOR II's `T3M4_K2`.

use std::collections::{BTreeMap, HashMap};

use tsl_formats::Install;
use tsl_formats::tlk::Tlk;
use tsl_formats::twoda::TwoDA;

use super::CliResult;
use crate::k1::current_2da;

/// How a table's rows are matched between the games.
#[derive(Clone, Copy)]
pub enum Key {
    /// The cell in this column (lowercased, trimmed).
    Column(&'static str),
    /// The row label (tables whose labels are names, as loadscreens.2da's are module names).
    RowLabel,
}

/// What happens to a KOTOR I row whose key KOTOR II lacks (or has only with other content).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// Append KOTOR I's row to KOTOR II's table (shipped in override/).
    Append,
    /// Use this KOTOR II row instead (soundset.2da: a sound set is a .ssf of strrefs into
    /// KOTOR I's talk table, which can't come along; 0 is "None").
    Row(usize),
    /// Keep the value and report it.
    Report,
}

#[derive(Clone, Copy)]
pub struct Spec {
    pub table: &'static str,
    pub key: Key,
    /// Columns that must also be equal for KOTOR II's row to stand for KOTOR I's (the model
    /// columns of appearance.2da); the other columns are KOTOR II's rules, which apply.
    pub content: &'static [&'static str],
    pub missing: Missing,
}

const fn spec(table: &'static str, key: Key, content: &'static [&'static str], missing: Missing) -> Spec {
    Spec { table, key, content, missing }
}

const APPEARANCE_MODELS: &[&str] = &[
    "modeltype", "race", "racetex", "modela", "texa", "modelb", "texb", "modelc", "texc", "modeld", "texd", "modele", "texe",
    "modelf", "texf", "modelg", "texg", "modelh", "texh", "modeli", "texi", "modelj", "texj", "normalhead", "backuphead",
];

/// Every table a converted field can index, with how its rows are matched.
pub const SPECS: &[Spec] = &[
    spec("appearance", Key::Column("label"), APPEARANCE_MODELS, Missing::Append),
    spec("soundset", Key::Column("resref"), &[], Missing::Row(0)),
    spec("portraits", Key::Column("baseresref"), &[], Missing::Append),
    spec("placeables", Key::Column("label"), &["modelname"], Missing::Append),
    spec("genericdoors", Key::Column("label"), &["modelname"], Missing::Append),
    spec("doortypes", Key::Column("label"), &["model"], Missing::Append),
    spec("loadscreens", Key::RowLabel, &["bmpresref"], Missing::Append),
    spec("ambientsound", Key::Column("resource"), &[], Missing::Append),
    spec("ambientmusic", Key::Column("resource"), &[], Missing::Append),
    spec("camerastyle", Key::Column("name"), &[], Missing::Report),
    spec("racialtypes", Key::Column("label"), &[], Missing::Report),
    spec("subrace", Key::Column("label"), &[], Missing::Report),
    spec("gender", Key::Column("name"), &[], Missing::Report),
    spec("repute", Key::Column("label"), &[], Missing::Report),
    spec("bodybag", Key::Column("label"), &[], Missing::Report),
    spec("creaturespeed", Key::Column("label"), &[], Missing::Report),
    spec("ranges", Key::Column("label"), &[], Missing::Report),
    spec("classes", Key::Column("label"), &[], Missing::Report),
    spec("spells", Key::Column("label"), &[], Missing::Report),
    spec("feat", Key::Column("label"), &[], Missing::Report),
    spec("traps", Key::Column("label"), &[], Missing::Report),
    spec("encdifficulty", Key::Column("label"), &[], Missing::Report),
    spec("baseitems", Key::Column("label"), &[], Missing::Report),
    spec("itempropdef", Key::Column("label"), &[], Missing::Report),
    spec("iprp_costtable", Key::Column("name"), &[], Missing::Report),
    spec("iprp_paramtable", Key::Column("name"), &[], Missing::Report),
];

pub fn spec_of(table: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.table.eq_ignore_ascii_case(table))
}

/// Where a KOTOR I row went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// KOTOR II has the row under the same number.
    Same(usize),
    /// KOTOR II has it under another number.
    Moved(usize),
    /// Appended to KOTOR II's table at this row.
    Appended(usize),
    /// KOTOR II lacks it; this row stands in (Missing::Row).
    Fallback(usize),
    /// KOTOR II lacks it and nothing stands in; the value is kept.
    Unmatched(String),
}

impl Resolution {
    pub fn row(&self) -> Option<usize> {
        match *self {
            Resolution::Same(r) | Resolution::Moved(r) | Resolution::Appended(r) | Resolution::Fallback(r) => Some(r),
            Resolution::Unmatched(_) => None,
        }
    }
}

pub struct Tables<'a> {
    /// The installs the tables are read from (none in tests, which preload them).
    k1: Option<&'a Install>,
    k2: Option<&'a Install>,
    k1_tables: HashMap<String, Option<TwoDA>>,
    /// KOTOR II's tables as the game loads them, rows appended to them included.
    k2_tables: HashMap<String, Option<(TwoDA, &'static str)>>,
    /// Per table, the rows appended (KOTOR II row, KOTOR I row).
    pub appended: BTreeMap<String, Vec<(usize, usize)>>,
    memo: HashMap<(String, usize), Resolution>,
}

fn norm(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

impl<'a> Tables<'a> {
    pub fn new(k1: Option<&'a Install>, k2: Option<&'a Install>) -> Tables<'a> {
        Tables { k1, k2, k1_tables: HashMap::new(), k2_tables: HashMap::new(), appended: BTreeMap::new(), memo: HashMap::new() }
    }

    pub fn k1(&mut self, name: &str) -> CliResult<Option<&TwoDA>> {
        let key = name.to_ascii_lowercase();
        if !self.k1_tables.contains_key(&key) {
            let table = match self.k1 {
                Some(install) => current_2da(install, &key)?.map(|(t, _)| t),
                None => None,
            };
            self.k1_tables.insert(key.clone(), table);
        }
        Ok(self.k1_tables[&key].as_ref())
    }

    pub fn k2(&mut self, name: &str) -> CliResult<Option<&TwoDA>> {
        let key = name.to_ascii_lowercase();
        if !self.k2_tables.contains_key(&key) {
            let table = match self.k2 {
                Some(install) => current_2da(install, &key)?,
                None => None,
            };
            self.k2_tables.insert(key.clone(), table);
        }
        Ok(self.k2_tables[&key].as_ref().map(|(t, _)| t))
    }

    /// Where KOTOR II's table was read from ("override" or "BIFs").
    pub fn k2_source(&self, name: &str) -> &'static str {
        self.k2_tables.get(&name.to_ascii_lowercase()).and_then(|t| t.as_ref()).map_or("-", |(_, s)| *s)
    }

    /// KOTOR II's table with its appended rows, for writing to override/.
    pub fn k2_table(&self, name: &str) -> Option<&TwoDA> {
        self.k2_tables.get(&name.to_ascii_lowercase()).and_then(|t| t.as_ref()).map(|(t, _)| t)
    }

    /// Puts tables in place of the installs' (tests).
    #[cfg(test)]
    pub fn preload(&mut self, name: &str, k1: TwoDA, k2: TwoDA) {
        self.k1_tables.insert(name.to_string(), Some(k1));
        self.k2_tables.insert(name.to_string(), Some((k2, "test")));
    }

    pub fn k2_table_mut(&mut self, name: &str) -> Option<&mut TwoDA> {
        self.k2_tables.get_mut(&name.to_ascii_lowercase()).and_then(|t| t.as_mut()).map(|(t, _)| t)
    }

    /// The KOTOR II row for KOTOR I's `row` of `spec.table`, appending it if the spec says so.
    /// `k1_tlk`/`k2_tlk` decide what happens to strref cells of an appended row.
    pub fn resolve(&mut self, spec: &Spec, row: usize, k1_tlk: &Tlk, k2_tlk: &Tlk) -> CliResult<Resolution> {
        let memo_key = (spec.table.to_string(), row);
        if let Some(r) = self.memo.get(&memo_key) {
            return Ok(r.clone());
        }
        let resolution = self.find(spec, row, k1_tlk, k2_tlk)?;
        self.memo.insert(memo_key, resolution.clone());
        Ok(resolution)
    }

    fn find(&mut self, spec: &Spec, row: usize, k1_tlk: &Tlk, k2_tlk: &Tlk) -> CliResult<Resolution> {
        let a = self.k1(spec.table)?.ok_or_else(|| format!("KOTOR I has no {}.2da", spec.table))?;
        if row >= a.rows() {
            return Ok(Resolution::Unmatched(format!("KOTOR I's {}.2da has no row {row}", spec.table)));
        }
        let key_of = |t: &TwoDA, r: usize| -> String {
            match spec.key {
                Key::Column(c) => t.column(c).map(|i| norm(t.cell(r, i))).unwrap_or_default(),
                Key::RowLabel => norm(&t.row_labels[r]),
            }
        };
        let content_of = |t: &TwoDA, r: usize| -> Vec<String> {
            spec.content.iter().map(|c| t.column(c).map(|i| norm(t.cell(r, i))).unwrap_or_default()).collect()
        };
        let key = key_of(a, row);
        let content = content_of(a, row);
        let a_row: Vec<(String, String)> = a.columns.iter().cloned().zip(a.row(row).iter().cloned()).collect();
        let a_label = a.row_labels[row].clone();
        let b = self.k2(spec.table)?.ok_or_else(|| format!("KOTOR II has no {}.2da", spec.table))?;
        // Rows with the key, the same row number first. An empty key is a "none" row
        // (portraits.2da row 0; ambientmusic.2da row 0 in KOTOR I, which KOTOR II gave
        // mus_main and left 53 empty): KOTOR II's row with an empty key does the same.
        let mut candidates: Vec<usize> = Vec::new();
        if row < b.rows() && key_of(b, row) == key {
            candidates.push(row);
        }
        candidates.extend((0..b.rows()).filter(|&r| r != row && key_of(b, r) == key));
        if let Some(&found) = candidates.iter().find(|&&r| content_of(b, r) == content) {
            return Ok(if found == row { Resolution::Same(found) } else { Resolution::Moved(found) });
        }
        let why = if candidates.is_empty() {
            format!("KOTOR II's {}.2da has no {key:?}", spec.table)
        } else {
            format!("KOTOR II's {}.2da has {key:?} with other {}", spec.table, spec.content.join("/"))
        };
        match spec.missing {
            Missing::Row(r) => Ok(Resolution::Fallback(r)),
            Missing::Report => Ok(Resolution::Unmatched(why)),
            Missing::Append => {
                let numbered = b.row_labels.iter().enumerate().all(|(i, l)| l.trim() == i.to_string());
                let cells: Vec<String> = b
                    .columns
                    .iter()
                    .map(|c| {
                        let cell = a_row.iter().find(|(name, _)| name.eq_ignore_ascii_case(c)).map(|(_, v)| v.clone()).unwrap_or_default();
                        strref_cell(c, cell, k1_tlk, k2_tlk)
                    })
                    .collect();
                let new_row = b.rows();
                let label = if numbered { new_row.to_string() } else { a_label };
                let entry = self.k2_tables.get_mut(&spec.table.to_ascii_lowercase()).and_then(|t| t.as_mut());
                let Some((table, _)) = entry else { return Ok(Resolution::Unmatched(why)) };
                table.push_row(label, cells);
                self.appended.entry(spec.table.to_string()).or_default().push((new_row, row));
                Ok(Resolution::Appended(new_row))
            }
        }
    }

    /// The row KOTOR I's `row` of `table` has in KOTOR II when the two tables share their rows
    /// (item property subtypes, cost and parameter tables): the same number with the same
    /// first-column key, else by key. None if KOTOR II lacks it.
    pub fn same_or_by_key(&mut self, table: &str, row: usize) -> CliResult<Option<usize>> {
        let Some(a) = self.k1(table)? else { return Ok(None) };
        if row >= a.rows() {
            return Ok(None);
        }
        let key_column = ["label", "name", "resref"].into_iter().find_map(|c| a.column(c));
        let (a_key, a_cells) = match key_column {
            Some(c) => (norm(a.cell(row, c)), Vec::new()),
            None => (String::new(), a.row(row).iter().map(|c| norm(c)).collect::<Vec<_>>()),
        };
        let column_name = key_column.map(|c| a.columns[c].clone());
        let Some(b) = self.k2(table)? else { return Ok(None) };
        let b_key = |r: usize| -> String {
            match &column_name {
                Some(name) => b.column(name).map(|c| norm(b.cell(r, c))).unwrap_or_default(),
                None => String::new(),
            }
        };
        if column_name.is_none() {
            // No key column: the same cells at the same row.
            let same = row < b.rows() && b.row(row).iter().map(|c| norm(c)).collect::<Vec<_>>() == a_cells;
            return Ok(same.then_some(row));
        }
        if row < b.rows() && b_key(row) == a_key {
            return Ok(Some(row));
        }
        if a_key.is_empty() {
            return Ok(None);
        }
        Ok((0..b.rows()).find(|&r| b_key(r) == a_key))
    }
}

/// A cell of an appended row: strref columns keep their number only where KOTOR II's talk
/// table has the same text there, and are emptied otherwise.
fn strref_cell(column: &str, cell: String, k1_tlk: &Tlk, k2_tlk: &Tlk) -> String {
    let is_strref_column = ["description", "strref", "string_ref", "name", "strrefname"].iter().any(|c| column.eq_ignore_ascii_case(c));
    match cell.trim().parse::<u32>() {
        Ok(strref) if is_strref_column => {
            let ours = k1_tlk.text(strref).unwrap_or_default();
            if !ours.is_empty() && k2_tlk.text(strref).unwrap_or_default() == ours { cell } else { String::new() }
        }
        _ => cell,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(columns: &[&str], rows: &[&[&str]]) -> TwoDA {
        let mut t = TwoDA::new(columns.iter().map(|c| c.to_string()).collect());
        for (i, row) in rows.iter().enumerate() {
            t.push_row(i.to_string(), row.iter().map(|c| c.to_string()).collect());
        }
        t
    }

    fn tlk() -> Tlk {
        // An empty talk table (header only).
        let mut data = b"TLK V3.0".to_vec();
        data.extend([0u8; 4]);
        data.extend(0u32.to_le_bytes());
        data.extend(20u32.to_le_bytes());
        Tlk::parse(data).unwrap()
    }

    #[test]
    fn rows_are_found_by_key_and_appended_when_missing() {
        let mut t = Tables::new(None, None);
        // soundset.2da: KOTOR I's row 2 "Kinrath" is KOTOR II's row 1; row 3 is KOTOR I only.
        t.preload(
            "soundset",
            table(&["label", "resref"], &[&["None", ""], &["Bantha", "c_bantha"], &["Kinrath", "c_kinrath"], &["Mando", "n_mando"]]),
            table(&["label", "resref"], &[&["None", ""], &["Kinrath", "c_kinrath"], &["T3M4_K2", "p_t3m4"]]),
        );
        // ambientmusic.2da: KOTOR I's row 0 is "none"; KOTOR II's row 0 plays music and its
        // row 2 is the empty one.
        t.preload(
            "ambientmusic",
            table(&["description", "resource"], &[&["", ""], &["37635", "mus_bat_shadow"]]),
            table(&["description", "resource"], &[&["115701", "mus_main"], &["1", "mus_kreia"], &["363", ""]]),
        );
        let (k1, k2) = (tlk(), tlk());
        let soundset = spec_of("soundset").unwrap();
        assert_eq!(t.resolve(soundset, 2, &k1, &k2).unwrap(), Resolution::Moved(1));
        assert_eq!(t.resolve(soundset, 0, &k1, &k2).unwrap(), Resolution::Same(0));
        // Missing sound sets fall back to "None" (their .ssf names KOTOR I's strrefs).
        assert_eq!(t.resolve(soundset, 3, &k1, &k2).unwrap(), Resolution::Fallback(0));
        let music = spec_of("ambientmusic").unwrap();
        assert_eq!(t.resolve(music, 0, &k1, &k2).unwrap(), Resolution::Moved(2));
        assert_eq!(t.resolve(music, 1, &k1, &k2).unwrap(), Resolution::Appended(3));
        // Asked again, the same row (no second append).
        assert_eq!(t.resolve(music, 1, &k1, &k2).unwrap(), Resolution::Appended(3));
        let appended = t.k2_table("ambientmusic").unwrap();
        assert_eq!(appended.rows(), 4);
        assert_eq!(appended.row_labels[3], "3");
        // The description strref holds other text in KOTOR II's talk table: emptied.
        assert_eq!(appended.row(3), ["", "mus_bat_shadow"]);
        assert_eq!(t.appended["ambientmusic"], [(3, 1)]);
        // Out-of-range row in same_or_by_key must return Ok(None) instead of panicking.
        assert_eq!(t.same_or_by_key("soundset", 999).unwrap(), None);
    }
}
