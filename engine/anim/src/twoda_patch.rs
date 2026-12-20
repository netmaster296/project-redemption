//! Declarative in-memory 2DA delta patching (`TwoDaPatch`) for `TwoDA` and `C2da` bytes.
//!
//! Instead of shipping modified copyrighted `animations.2da` or `combatanimations.2da` files
//! (which would both redistribute game assets and overwrite TSLRCM / third-party mod rows),
//! Project Redemption declares compact TOML cell/row deltas applied in memory in `Redeemed` mode.
//!
//! New custom rows are restricted to the safe row ID range [`CUSTOM_ROW_MIN`]..=[`CUSTOM_ROW_MAX`]
//! (`1800..=9999`), avoiding vanilla rows (`0..570`), cutscene rows (`1000..=1727`), and server
//! animation IDs (`10000+`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use toml_edit::{Document, Item, TableLike};
use tsl_formats::twoda::TwoDA;

use crate::{AnimError, Result};

/// Lowest row ID allowed when appending brand-new custom rows via `[[upsert_row]]`.
pub const CUSTOM_ROW_MIN: usize = 1800;

/// Highest row ID allowed when appending brand-new custom rows via `[[upsert_row]]`.
pub const CUSTOM_ROW_MAX: usize = 9999;

/// Modifies an existing row in place (`[[set_row]]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetRowOp {
    pub row: usize,
    pub label: Option<String>,
    pub cells: BTreeMap<String, String>,
}

/// Modifies an existing row or appends rows up to `row` (`[[upsert_row]]`).
/// When creating a new row (`row >= table.rows`), `row` must lie in `1800..=9999`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpsertRowOp {
    pub row: usize,
    pub label: Option<String>,
    pub cells: BTreeMap<String, String>,
}

/// Declarative patch targeting one 2DA table (e.g. `"animations"` or `"combatanimations"`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TwoDaPatch {
    /// Lowercase 2DA resref without extension (e.g. `"animations"`).
    pub target: String,
    pub set_rows: Vec<SetRowOp>,
    pub upsert_rows: Vec<UpsertRowOp>,
}

/// Summary of mutations performed by applying one or more [`TwoDaPatch`]es.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PatchStats {
    pub rows_updated: usize,
    pub rows_inserted: usize,
    pub cells_written: usize,
}

impl PatchStats {
    fn add(&mut self, other: PatchStats) {
        self.rows_updated += other.rows_updated;
        self.rows_inserted += other.rows_inserted;
        self.cells_written += other.cells_written;
    }
}

impl TwoDaPatch {
    /// Parses a `*.patch.toml` document.
    pub fn parse(toml_str: &str) -> Result<Self> {
        let doc = Document::parse(toml_str).map_err(|e| AnimError::Toml(e.to_string()))?;
        let root = doc.as_table();
        let target = root
            .get("target")
            .and_then(Item::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AnimError::InvalidPatch("2DA patch missing non-empty `target`".into()))?
            .to_ascii_lowercase();

        let mut set_rows = Vec::new();
        if let Some(items) = root.get("set_row") {
            let arr = items
                .as_array_of_tables()
                .ok_or_else(|| AnimError::InvalidPatch("`set_row` must be an array of tables".into()))?;
            for table in arr.iter() {
                let (row, label, cells) = parse_row_op(table, "set_row")?;
                set_rows.push(SetRowOp { row, label, cells });
            }
        }

        let mut upsert_rows = Vec::new();
        if let Some(items) = root.get("upsert_row") {
            let arr = items
                .as_array_of_tables()
                .ok_or_else(|| AnimError::InvalidPatch("`upsert_row` must be an array of tables".into()))?;
            for table in arr.iter() {
                let (row, label, cells) = parse_row_op(table, "upsert_row")?;
                upsert_rows.push(UpsertRowOp { row, label, cells });
            }
        }

        Ok(TwoDaPatch { target, set_rows, upsert_rows })
    }

    /// Loads a `*.patch.toml` file from disk.
    pub fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path)?;
        Self::parse(&text)
    }

    /// Built-in declarative delta fixing Obsidian's copy-paste bug in vanilla `animations.2da`
    /// rows `539..=556`, where all three weapon stances (`1H`, `2H`, `1H_1H`) mistakenly point
    /// to `g2r2..g2r7` instead of `g2r*` (1H), `g3r*` (2H), and `g4r*` (DW).
    pub fn fix_vanilla_form_stances() -> Self {
        let mut set_rows = Vec::with_capacity(18);
        // Forms 2..=7 (Makashi=2, Soresu=3, Ataru=4, Shien=5, Niman=6, Juyo=7) occupy
        // rows 539..=556 in triples of (1H, 2H, 1H_1H).
        for form_digit in 2u8..=7 {
            let base_row = 539 + usize::from(form_digit - 2) * 3;
            for (offset, prefix) in [(0usize, "g2r"), (1usize, "g3r"), (2usize, "g4r")] {
                let mut cells = BTreeMap::new();
                cells.insert("name".into(), format!("{prefix}{form_digit}"));
                set_rows.push(SetRowOp { row: base_row + offset, label: None, cells });
            }
        }
        TwoDaPatch { target: "animations".into(), set_rows, upsert_rows: Vec::new() }
    }

    /// Applies this patch directly to a parsed [`TwoDA`].
    pub fn apply_to_twoda(&self, table: &mut TwoDA) -> Result<PatchStats> {
        let mut stats = PatchStats::default();
        for op in &self.set_rows {
            if op.row >= table.rows() {
                return Err(AnimError::InvalidPatch(format!(
                    "{}: set_row {} out of bounds (table has {} rows)",
                    self.target,
                    op.row,
                    table.rows()
                )));
            }
            if let Some(label) = &op.label {
                table.row_labels[op.row] = label.clone();
            }
            stats.cells_written += write_cells(table, &self.target, op.row, &op.cells)?;
            stats.rows_updated += 1;
        }
        for op in &self.upsert_rows {
            let inserted = op.row >= table.rows();
            if inserted {
                if !(CUSTOM_ROW_MIN..=CUSTOM_ROW_MAX).contains(&op.row) {
                    return Err(AnimError::InvalidPatch(format!(
                        "{}: upsert_row {} creates a new row outside safe custom range {}..={}",
                        self.target, op.row, CUSTOM_ROW_MIN, CUSTOM_ROW_MAX
                    )));
                }
                while table.rows() <= op.row {
                    let next_row = table.rows();
                    table.push_row(next_row.to_string(), Vec::new());
                }
                stats.rows_inserted += 1;
            } else {
                stats.rows_updated += 1;
            }
            if let Some(label) = &op.label {
                table.row_labels[op.row] = label.clone();
            }
            stats.cells_written += write_cells(table, &self.target, op.row, &op.cells)?;
        }
        Ok(stats)
    }
}

/// Applies every patch whose `target` matches `table_name` (case-insensitive) to `table`.
pub fn apply_patches_to_twoda(table: &mut TwoDA, table_name: &str, patches: &[TwoDaPatch]) -> Result<PatchStats> {
    let mut total = PatchStats::default();
    for patch in patches {
        if patch.target.eq_ignore_ascii_case(table_name) {
            total.add(patch.apply_to_twoda(table)?);
        }
    }
    Ok(total)
}

/// Applies all matching patches to raw 2DA bytes (`2DA V2.b` or `2DA V2.0`) and re-encodes them
/// so both [`TwoDA::parse`] and `tsl_world::c2da::C2da::load` see the exact same patched rows.
///
/// If no patch matches `table_name`, returns the original bytes untouched with zero allocations
/// beyond copying `raw`.
pub fn apply_patches_to_bytes(raw: &[u8], table_name: &str, patches: &[TwoDaPatch]) -> Result<(Vec<u8>, PatchStats)> {
    let matching: Vec<&TwoDaPatch> = patches.iter().filter(|p| p.target.eq_ignore_ascii_case(table_name)).collect();
    if matching.is_empty() {
        return Ok((raw.to_vec(), PatchStats::default()));
    }
    let mut table = TwoDA::parse(raw)?;
    let mut total = PatchStats::default();
    for patch in matching {
        total.add(patch.apply_to_twoda(&mut table)?);
    }
    // Prefer binary V2.b; fall back to text V2.0 if string pool exceeds 64 KB (both TwoDA and C2da parse V2.0).
    let encoded = match table.write() {
        Ok(bytes) => bytes,
        Err(_) => write_text_v20(&table),
    };
    Ok((encoded, total))
}

fn write_cells(table: &mut TwoDA, target: &str, row: usize, cells: &BTreeMap<String, String>) -> Result<usize> {
    let mut written = 0usize;
    for (col_name, value) in cells {
        let col = table.column(col_name).ok_or_else(|| {
            AnimError::InvalidPatch(format!("{target}: unknown column {col_name:?} on row {row}"))
        })?;
        let stored = if value == "****" { String::new() } else { value.clone() };
        table.set_cell(row, col, stored);
        written += 1;
    }
    Ok(written)
}

fn parse_row_op(table: &dyn TableLike, kind: &str) -> Result<(usize, Option<String>, BTreeMap<String, String>)> {
    let row_i64 = table
        .get("row")
        .and_then(Item::as_integer)
        .ok_or_else(|| AnimError::InvalidPatch(format!("{kind}: missing integer `row`")))?;
    let row = usize::try_from(row_i64)
        .map_err(|_| AnimError::InvalidPatch(format!("{kind}: negative row index {row_i64}")))?;
    let label = match table.get("label") {
        Some(item) => Some(
            item.as_str()
                .ok_or_else(|| AnimError::InvalidPatch(format!("{kind} row {row}: `label` must be a string")))?
                .to_string(),
        ),
        None => None,
    };
    let mut cells = BTreeMap::new();
    if let Some(cells_item) = table.get("cells") {
        let cells_table: &dyn TableLike = cells_item
            .as_table_like()
            .ok_or_else(|| AnimError::InvalidPatch(format!("{kind} row {row}: `cells` must be a table")))?;
        for (k, v) in cells_table.iter() {
            let text = item_to_cell_string(v)
                .ok_or_else(|| AnimError::InvalidPatch(format!("{kind} row {row}: cell {k:?} has unsupported type")))?;
            cells.insert(k.to_string(), text);
        }
    }
    Ok((row, label, cells))
}

fn item_to_cell_string(item: &Item) -> Option<String> {
    if let Some(s) = item.as_str() {
        return Some(s.to_string());
    }
    if let Some(i) = item.as_integer() {
        return Some(i.to_string());
    }
    if let Some(f) = item.as_float() {
        return Some(f.to_string());
    }
    if let Some(b) = item.as_bool() {
        return Some(if b { "1".into() } else { "0".into() });
    }
    None
}

/// Encodes a [`TwoDA`] in ASCII `2DA V2.0` format (used as fallback when string data > 64 KB).
pub fn write_text_v20(table: &TwoDA) -> Vec<u8> {
    use std::fmt::Write as _;
    let mut out = String::from("2DA V2.0\n\n");
    for col in &table.columns {
        let _ = write!(out, "  {col}");
    }
    out.push('\n');
    for r in 0..table.rows() {
        let label = table.row_labels.get(r).map(String::as_str).unwrap_or("");
        if label.is_empty() {
            let _ = write!(out, "{r}");
        } else {
            out.push_str(label);
        }
        for c in 0..table.columns.len() {
            let cell = table.cell(r, c);
            if cell.is_empty() {
                out.push_str("  ****");
            } else if cell.chars().any(char::is_whitespace) {
                let _ = write!(out, "  \"{cell}\"");
            } else {
                let _ = write!(out, "  {cell}");
            }
        }
        out.push('\n');
    }
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_animations_2da() -> TwoDA {
        let mut t = TwoDA::new(vec![
            "name".into(),
            "description".into(),
            "stationary".into(),
            "looping".into(),
            "fireforget".into(),
            "combat".into(),
        ]);
        for r in 0..557 {
            let name = match r {
                539..=541 => "g2r2",
                542..=544 => "g2r3",
                545..=547 => "g2r4",
                548..=550 => "g2r5",
                551..=553 => "g2r6",
                554..=556 => "g2r7",
                _ => "pause1",
            };
            t.push_row(
                r.to_string(),
                vec![name.into(), format!("row_{r}"), "1".into(), "1".into(), "0".into(), "0".into()],
            );
        }
        t
    }

    #[test]
    fn fixes_vanilla_form_stance_copy_paste_bug() {
        let mut t = sample_animations_2da();
        let patch = TwoDaPatch::fix_vanilla_form_stances();
        let stats = patch.apply_to_twoda(&mut t).unwrap();
        assert_eq!(stats.rows_updated, 18);
        assert_eq!(stats.rows_inserted, 0);
        // Makashi 1H / 2H / DW
        assert_eq!(t.get(539, "name"), Some("g2r2"));
        assert_eq!(t.get(540, "name"), Some("g3r2"));
        assert_eq!(t.get(541, "name"), Some("g4r2"));
        // Soresu 1H / 2H / DW
        assert_eq!(t.get(542, "name"), Some("g2r3"));
        assert_eq!(t.get(543, "name"), Some("g3r3"));
        assert_eq!(t.get(544, "name"), Some("g4r3"));
        // Juyo 1H / 2H / DW
        assert_eq!(t.get(554, "name"), Some("g2r7"));
        assert_eq!(t.get(555, "name"), Some("g3r7"));
        assert_eq!(t.get(556, "name"), Some("g4r7"));
    }

    #[test]
    fn parses_toml_patch_and_upserts_custom_rows_in_safe_range() {
        let toml = r#"
target = "animations"

[[set_row]]
row = 540
cells = { name = "g3r2" }

[[upsert_row]]
row = 1800
label = "RK_Jab"
cells = { name = "rk_jab", stationary = "0", looping = 0, fireforget = 1, combat = true }
"#;
        let patch = TwoDaPatch::parse(toml).unwrap();
        let mut t = sample_animations_2da();
        let stats = patch.apply_to_twoda(&mut t).unwrap();
        assert_eq!(stats.rows_updated, 1);
        assert_eq!(stats.rows_inserted, 1);
        assert_eq!(t.rows(), 1801);
        assert_eq!(t.get(540, "name"), Some("g3r2"));
        assert_eq!(t.row_labels[1800], "RK_Jab");
        assert_eq!(t.get(1800, "name"), Some("rk_jab"));
        assert_eq!(t.get(1800, "fireforget"), Some("1"));
        assert_eq!(t.get(1800, "combat"), Some("1"));
        // Padded rows have empty cells.
        assert_eq!(t.get(1000, "name"), None);
    }

    #[test]
    fn rejects_new_rows_outside_safe_custom_range() {
        let mut t = sample_animations_2da();
        // Cutscene range 1000..=1727 must be rejected when creating new rows.
        let bad_cutscene = TwoDaPatch::parse(
            r#"
target = "animations"
[[upsert_row]]
row = 1050
cells = { name = "illegal" }
"#,
        )
        .unwrap();
        assert!(bad_cutscene.apply_to_twoda(&mut t).is_err());

        // Server animation ID range >= 10000 must be rejected.
        let bad_server = TwoDaPatch::parse(
            r#"
target = "animations"
[[upsert_row]]
row = 10000
cells = { name = "illegal" }
"#,
        )
        .unwrap();
        assert!(bad_server.apply_to_twoda(&mut t).is_err());
    }

    #[test]
    fn bytes_roundtrip_preserves_binary_and_patches_cleanly() {
        let t = sample_animations_2da();
        let raw = t.write().unwrap();
        let patches = [TwoDaPatch::fix_vanilla_form_stances()];
        let (patched_bytes, stats) = apply_patches_to_bytes(&raw, "animations", &patches).unwrap();
        assert_eq!(stats.rows_updated, 18);
        let parsed = TwoDA::parse(&patched_bytes).unwrap();
        assert_eq!(parsed.get(540, "name"), Some("g3r2"));
        assert_eq!(parsed.get(556, "name"), Some("g4r7"));

        // Non-matching table name returns raw untouched.
        let (same, zero) = apply_patches_to_bytes(&raw, "appearance", &patches).unwrap();
        assert_eq!(zero, PatchStats::default());
        assert_eq!(same, raw);
    }
}
