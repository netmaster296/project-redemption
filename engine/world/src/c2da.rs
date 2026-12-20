//! C2DA, a 2DA table as the game loads and reads it: Load2DArray's parse (`parse`, the game's
//! own tokenizer) and the readers GetCExoStringEntry, GetINTEntry and GetFLOATEntry, with
//! their found flags, defaults and number parsing. legacy-hook builds the game's tables from
//! the same plans and answers the game's reads with the same rules over its memory.

pub mod parse;

use crate::crt;
use parse::{Plan, TextCell};

/// A loaded table: the resource bytes (packed tables are read in place, their names' tabs
/// turned into NULs as the game does) and the plan Load2DArray made of them.
pub struct C2da {
    bytes: Vec<u8>,
    plan: Plan,
}

/// The bytes up to the first NUL (or the end).
fn c_str(bytes: &[u8]) -> &[u8] {
    &bytes[..bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len())]
}

/// _stricmp(heading, query) == 0.
fn same_name(heading: &[u8], query: &[u8]) -> bool {
    heading.len() == query.len() && heading.eq_ignore_ascii_case(query)
}

impl C2da {
    /// A 2DA file ("2DA V2.b" packed, else text), loaded as Load2DArray loads it. Err for what
    /// the game would read past the resource for, or no column names.
    pub fn load(file: &[u8]) -> Result<C2da, &'static str> {
        let magic = file.get(..8).ok_or("shorter than the 2DA magic")?;
        let packed = magic == b"2DA V2.b";
        let mut bytes = file[8..].to_vec();
        let plan = parse::plan(&bytes, packed)?;
        match &plan {
            Plan::NoColumns => return Err("no column names"),
            Plan::Packed(p) => {
                for &at in &p.terminators {
                    bytes[at] = 0;
                }
            }
            Plan::Text(_) => {}
        }
        Ok(C2da { bytes, plan })
    }

    pub fn rows(&self) -> i32 {
        match &self.plan {
            Plan::Packed(p) => p.rows,
            Plan::Text(t) => t.rows.as_ref().map_or(0, |r| r.len() as i32),
            Plan::NoColumns => 0,
        }
    }

    pub fn columns(&self) -> i32 {
        match &self.plan {
            Plan::Packed(p) => p.columns,
            Plan::Text(t) => t.columns.len() as i32,
            Plan::NoColumns => 0,
        }
    }

    /// The table's default (a "DEFAULT:" line), which reads of missing cells give.
    pub fn default(&self) -> Option<&[u8]> {
        self.plan.default()
    }

    fn at(&self, at: usize) -> &[u8] {
        c_str(self.bytes.get(at..).unwrap_or(&[]))
    }

    fn word(&self, at: usize) -> u16 {
        self.bytes.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
    }

    /// GetColumnIndex: the first column named `name` ignoring ASCII case, or -1.
    pub fn column_index(&self, name: &[u8]) -> i32 {
        let name = c_str(name);
        let found = match &self.plan {
            Plan::Packed(p) => p.column_offsets.iter().position(|&o| same_name(self.at(p.header + o as usize), name)),
            Plan::Text(t) => t.columns.iter().position(|c| same_name(c_str(c), name)),
            Plan::NoColumns => None,
        };
        found.map_or(-1, |i| i as i32)
    }

    /// The cell a reader reads, or None (a missing row or column: the default).
    fn locate(&self, row: i32, column: &[u8]) -> Option<(i32, i32)> {
        let column = self.column_index(column);
        (row >= 0 && row < self.rows() && column != -1).then_some((row, column))
    }

    /// A located cell's text, and whether it counts as empty (CExoString::operator==("")).
    fn cell(&self, row: i32, column: i32) -> &[u8] {
        match &self.plan {
            Plan::Packed(p) => {
                let index = (row as u32).wrapping_mul(p.columns as u32).wrapping_add(column as u32) as usize;
                let offset = self.word(p.cell_offsets.wrapping_add(index.wrapping_mul(2)));
                self.at(p.cell_text + offset as usize)
            }
            Plan::Text(t) => match t.rows.as_ref().and_then(|r| r.get(row as usize)).and_then(|r| r.cells.get(column as usize)) {
                Some(TextCell::Value(v)) => c_str(v),
                Some(TextCell::Default) => c_str(self.default().unwrap_or(&[])),
                _ => &[],
            },
            Plan::NoColumns => &[],
        }
    }

    /// GetCExoStringEntry(row, column): the text the out-string is set to (the
    /// table's default for a missing row or column) and whether the cell was found (there and
    /// not empty).
    pub fn string_entry(&self, row: i32, column: &[u8]) -> (Vec<u8>, bool) {
        let Some((r, c)) = self.locate(row, column) else { return (c_str(self.default().unwrap_or(&[])).to_vec(), false) };
        let text = self.cell(r, c);
        (text.to_vec(), !text.is_empty())
    }

    /// GetINTEntry(row, column): the value stored (None: the out-value is left as it
    /// was) and whether found. Missing: atol(default). Packed: sscanf "%i" into 0. Text: an
    /// empty cell is 0 and not found; "0x..." longer than 2 is sscanf "%x" (not zeroed first)
    /// otherwise atol.
    pub fn int_entry(&self, row: i32, column: &[u8]) -> (Option<i32>, bool) {
        let Some((r, c)) = self.locate(row, column) else { return (Some(self.default().map_or(0, |d| crt::atol(c_str(d)))), false) };
        self.int_cell(r, c)
    }

    /// Whether the table is the packed (binary) kind.
    pub fn is_packed(&self) -> bool {
        matches!(self.plan, Plan::Packed(_))
    }

    /// A column's name.
    pub fn column_name(&self, column: i32) -> Option<&[u8]> {
        if column < 0 || column >= self.columns() {
            return None;
        }
        Some(match &self.plan {
            Plan::Packed(p) => self.at(p.header + p.column_offsets[column as usize] as usize),
            Plan::Text(t) => c_str(&t.columns[column as usize]),
            Plan::NoColumns => return None,
        })
    }

    /// The row with this label (the lookups by a CExoString label: the first row whose label
    /// matches, ignoring case), None for none.
    pub fn row_by_label(&self, label: &[u8]) -> Option<i32> {
        match &self.plan {
            Plan::Packed(p) => (0..p.rows).find(|&i| same_name(self.at(p.header + p.row_offsets[i as usize] as usize), label)),
            Plan::Text(t) => t.rows.as_ref()?.iter().position(|r| same_name(&r.label, label)).map(|i| i as i32),
            Plan::NoColumns => None,
        }
    }

    /// A cell's text as the readers see it (None outside the table).
    pub fn cell_text(&self, row: i32, column: i32) -> Option<&[u8]> {
        (row >= 0 && row < self.rows() && column >= 0 && column < self.columns()).then(|| self.cell(row, column))
    }

    /// The cell at (row, column index), as the index readers
    /// locate it: None outside the table (the default is read).
    fn locate_at(&self, row: i32, column: i32) -> Option<(i32, i32)> {
        (row >= 0 && row < self.rows() && column >= 0 && column < self.columns()).then_some((row, column))
    }

    /// GetINTEntry(row, column index): as `int_entry`, by index.
    pub fn int_entry_at(&self, row: i32, column: i32) -> (Option<i32>, bool) {
        let Some((r, c)) = self.locate_at(row, column) else { return (Some(self.default().map_or(0, |d| crt::atol(c_str(d)))), false) };
        self.int_cell(r, c)
    }

    /// GetFLOATEntry(row, column index): as `float_entry`, by index.
    pub fn float_entry_at(&self, row: i32, column: i32) -> (f32, bool) {
        let Some((r, c)) = self.locate_at(row, column) else { return (self.default().map_or(0.0, |d| crt::to_f32(crt::atof(c_str(d)))), false) };
        self.float_cell(r, c)
    }

    fn int_cell(&self, r: i32, c: i32) -> (Option<i32>, bool) {
        let text = self.cell(r, c);
        if matches!(self.plan, Plan::Packed(_)) {
            return (Some(crt::scan_int(text, false).unwrap_or(0)), !text.is_empty());
        }
        if text.is_empty() {
            return (Some(0), false);
        }
        if text.len() > 2 && text[0] == b'0' && matches!(text[1], b'x' | b'X') {
            return (crt::scan_int(text, true), true);
        }
        (Some(crt::atol(text)), true)
    }

    fn float_cell(&self, r: i32, c: i32) -> (f32, bool) {
        let text = self.cell(r, c);
        if matches!(self.plan, Plan::Packed(_)) {
            return (crt::scan_float(text).unwrap_or(0.0), !text.is_empty());
        }
        if text.is_empty() {
            return (0.0, false);
        }
        (crt::to_f32(crt::atof(text)), true)
    }

    /// GetFLOATEntry(row, column): the value stored and whether found. Missing:
    /// (float)atof(default). Packed: sscanf "%f" into 0. Text: an empty cell is 0 and not
    /// found, otherwise (float)atof.
    pub fn float_entry(&self, row: i32, column: &[u8]) -> (f32, bool) {
        let Some((r, c)) = self.locate(row, column) else { return (self.default().map_or(0.0, |d| crt::to_f32(crt::atof(c_str(d)))), false) };
        self.float_cell(r, c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_tables() {
        let t = C2da::load(b"2DA V2.0\nDEFAULT: 7\n label Value Hex Script\n0 a 12 0x1f ****\n1 b\n").unwrap();
        assert_eq!((t.rows(), t.columns(), t.column_index(b"VALUE")), (2, 4, 1));
        assert_eq!(t.int_entry(0, b"value"), (Some(12), true));
        assert_eq!(t.int_entry(0, b"hex"), (Some(31), true));
        assert_eq!(t.string_entry(0, b"script"), (Vec::new(), false), "**** is empty");
        assert_eq!(t.string_entry(1, b"value"), (b"7".to_vec(), true), "a short row's cells are the default");
        assert_eq!(t.int_entry(5, b"value"), (Some(7), false), "a missing row reads the default");
        assert_eq!(t.int_entry(0, b"nothing"), (Some(7), false));
    }
}
