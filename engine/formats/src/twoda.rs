//! 2DA tables: the game's rules data (appearance.2da, classes.2da, spells.2da, ...). The game
//! ships the binary V2.b form; mods often use the text V2.0 form, so both are read.

use crate::bytes::{Reader, slice};
use crate::{Result, bad, text};

/// How the text form spells an empty cell.
const EMPTY: &str = "****";

#[derive(Debug)]
pub struct TwoDA {
    pub columns: Vec<String>,
    pub row_labels: Vec<String>,
    /// Row-major, `row_labels.len * columns.len` cells; empty cells are "".
    cells: Vec<String>,
    /// Read from the text V2.0 form (the game's C2DA reads a text table's numbers otherwise than a binary one's).
    text: bool,
}

impl TwoDA {
    pub fn parse(data: &[u8]) -> Result<TwoDA> {
        match data.get(..8) {
            Some(b"2DA V2.b") => parse_binary(data),
            Some(b"2DA V2.0") => parse_text(data),
            _ => Err(bad("not a 2DA V2.b or V2.0 file")),
        }
    }

    pub fn rows(&self) -> usize {
        self.row_labels.len()
    }

    /// Whether the table was read from the text V2.0 form (a table made here is the binary one's).
    pub fn is_text(&self) -> bool {
        self.text
    }

    pub fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.eq_ignore_ascii_case(name))
    }

    /// The cell's text, or "" if it is empty or out of range.
    pub fn cell(&self, row: usize, column: usize) -> &str {
        if row >= self.rows() || column >= self.columns.len() {
            return "";
        }
        &self.cells[row * self.columns.len() + column]
    }

    /// The cell by column name, or None if it is empty.
    pub fn get(&self, row: usize, column: &str) -> Option<&str> {
        Some(self.cell(row, self.column(column)?)).filter(|s| !s.is_empty())
    }

    /// An empty table with these columns.
    pub fn new(columns: Vec<String>) -> TwoDA {
        TwoDA { columns, row_labels: Vec::new(), cells: Vec::new(), text: false }
    }

    /// Appends a row; `cells` is cut or padded with empty cells to the column count.
    pub fn push_row(&mut self, label: impl Into<String>, mut cells: Vec<String>) {
        cells.resize(self.columns.len(), String::new());
        self.row_labels.push(label.into());
        self.cells.extend(cells);
    }

    /// The row's cells, one per column.
    pub fn row(&self, row: usize) -> &[String] {
        let n = self.columns.len();
        self.cells.get(row * n..(row + 1) * n).unwrap_or_default()
    }

    /// Sets one cell ("" empties it); out of range does nothing.
    pub fn set_cell(&mut self, row: usize, column: usize, value: impl Into<String>) {
        if row < self.rows() && column < self.columns.len() {
            let n = self.columns.len();
            self.cells[row * n + column] = value.into();
        }
    }

    /// The binary V2.b form the game ships (and C2DA::Load2DArray reads): the column names
    /// each ended by a tab and the list by a NUL, the row count, the row labels each ended by
    /// a tab, a 16-bit offset per cell into the string data, the data's size, then the data:
    /// each distinct cell text once, NUL-terminated, in order of first use (an empty cell is
    /// the empty string). Fails if the data outgrows the 16-bit offsets.
    pub fn write(&self) -> Result<Vec<u8>> {
        let mut out = b"2DA V2.b\n".to_vec();
        for name in &self.columns {
            out.extend(text::encode(name));
            out.push(b'\t');
        }
        out.push(0);
        out.extend((self.rows() as u32).to_le_bytes());
        for label in &self.row_labels {
            out.extend(text::encode(label));
            out.push(b'\t');
        }
        let mut data: Vec<u8> = Vec::new();
        let mut at: std::collections::HashMap<&str, u16> = std::collections::HashMap::new();
        let mut offsets = Vec::with_capacity(self.cells.len() * 2);
        for cell in &self.cells {
            let offset = match at.get(cell.as_str()) {
                Some(&offset) => offset,
                None => {
                    let offset = u16::try_from(data.len()).map_err(|_| bad("2DA: string data past 64 KB"))?;
                    data.extend(text::encode(cell));
                    data.push(0);
                    at.insert(cell, offset);
                    offset
                }
            };
            offsets.extend(offset.to_le_bytes());
        }
        out.extend(offsets);
        out.extend(u16::try_from(data.len()).map_err(|_| bad("2DA: string data past 64 KB"))?.to_le_bytes());
        out.extend(data);
        Ok(out)
    }
}

fn parse_binary(data: &[u8]) -> Result<TwoDA> {
    let mut r = Reader::at(data, 8);
    if r.u8()? != b'\n' {
        return Err(bad("2DA: missing newline after header"));
    }
    // Column names, each followed by a tab, and then a NUL. Some of KOTOR I's (the Steam
    // release's global.rim and miniglobal.rim) end each name with a NUL instead, so the list
    // ends with two. C2DA::Load2DArray reads both: it counts the names as tokens
    // (a NUL ends one) up to the first empty one, and ends each name at a tab or a NUL.
    let mut at = r.pos();
    let mut columns = Vec::new();
    loop {
        let name = field(data, at).ok_or_else(|| bad("2DA: unterminated column list"))?;
        at += name.len() + 1;
        if name.is_empty() {
            break;
        }
        columns.push(text::decode(name));
    }
    let mut r = Reader::at(data, at);
    let rows = r.usize()?;

    // Row labels end at a tab, or at a NUL in the same files.
    let mut row_labels = Vec::with_capacity(rows.min(data.len()));
    let mut at = r.pos();
    for _ in 0..rows {
        let label = field(data, at).ok_or_else(|| bad("2DA: unterminated row label"))?;
        row_labels.push(text::decode(label));
        at += label.len() + 1;
    }

    let cell_count = rows.checked_mul(columns.len()).ok_or_else(|| bad("2DA: too many cells"))?;
    let offsets_len = cell_count.checked_mul(2).ok_or_else(|| bad("2DA: too many cells"))?;
    let offsets = slice(data, at, offsets_len, "2DA cell offsets")?;
    let mut r = Reader::at(data, at + offsets_len);
    // The data size field isn't trusted: the game reads cells from the rest of the file, and
    // mod tools leave the field 0 (TSLRCM's portraits.2da).
    let _data_size = r.u16()?;
    let strings = data.get(r.pos()..).unwrap_or_default();

    let mut cells = Vec::with_capacity(cell_count);
    for offset in offsets.as_chunks::<2>().0 {
        let offset = u16::from_le_bytes(*offset) as usize;
        let tail = strings.get(offset..).ok_or_else(|| bad(format!("2DA: cell offset {offset:#x} past data")))?;
        let len = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
        cells.push(text::decode(&tail[..len]));
    }
    Ok(TwoDA { columns, row_labels, cells, text: false })
}

/// The bytes from `at` up to the next tab or NUL, or None if neither follows.
fn field(data: &[u8], at: usize) -> Option<&[u8]> {
    let rest = data.get(at..)?;
    rest.iter().position(|&b| b == b'\t' || b == 0).map(|len| &rest[..len])
}

fn parse_text(data: &[u8]) -> Result<TwoDA> {
    let source = text::decode(data);
    // Line 2 may hold "DEFAULT: <value>"; the column names are on the first later line with text.
    let mut lines = source.lines().skip(1).filter(|l| !l.trim().is_empty());
    let mut header = lines.next().ok_or_else(|| bad("2DA: no column names"))?;
    if header.trim_start().starts_with("DEFAULT:") {
        header = lines.next().ok_or_else(|| bad("2DA: no column names"))?;
    }
    let columns: Vec<String> = tokens(header).collect();
    let mut row_labels = Vec::new();
    let mut cells = Vec::new();
    for line in lines {
        let mut fields = tokens(line);
        row_labels.push(fields.next().unwrap_or_default());
        let row: Vec<String> = fields.map(|f| if f == EMPTY { String::new() } else { f }).collect();
        for i in 0..columns.len() {
            cells.push(row.get(i).cloned().unwrap_or_default());
        }
    }
    Ok(TwoDA { columns, row_labels, cells, text: true })
}

/// Whitespace-separated fields, where "double quotes" group a field containing spaces.
fn tokens(line: &str) -> impl Iterator<Item = String> + '_ {
    let mut rest = line.trim_start();
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let (field, tail) = match rest.strip_prefix('"') {
            Some(quoted) => match quoted.find('"') {
                Some(end) => (&quoted[..end], &quoted[end + 1..]),
                None => (quoted, ""),
            },
            None => rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len())),
        };
        rest = tail.trim_start();
        Some(field.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::TwoDA;

    #[test]
    fn binary() {
        let mut data = b"2DA V2.b\nlabel\tvalue\t\0".to_vec();
        data.extend(2u32.to_le_bytes());
        data.extend(b"0\t1\t");
        // Cells: ("first", "10"), ("", "20"); offsets into the string data below.
        for offset in [0u16, 6, 9, 10] {
            data.extend(offset.to_le_bytes());
        }
        let strings = b"first\x0010\x00\x0020\x00";
        data.extend((strings.len() as u16).to_le_bytes());
        data.extend(strings);

        let t = TwoDA::parse(&data).unwrap();
        assert_eq!(t.columns, ["label", "value"]);
        assert_eq!(t.row_labels, ["0", "1"]);
        assert_eq!(t.get(0, "LABEL"), Some("first"));
        assert_eq!(t.get(1, "label"), None);
        assert_eq!(t.cell(1, 1), "20");
    }

    #[test]
    fn binary_with_nul_separators() {
        // KOTOR I's global.rim bodybag.2da: names and row labels end with a NUL, not a tab.
        let mut data = b"2DA V2.b\nlabel\x00name\x00\x00".to_vec();
        data.extend(2u32.to_le_bytes());
        data.extend(b"0\x001\x00");
        for offset in [0u16, 8, 14, 16] {
            data.extend(offset.to_le_bytes());
        }
        let strings = b"default\x0038151\x000\x00Backpack\x00";
        data.extend((strings.len() as u16).to_le_bytes());
        data.extend(strings);

        let t = TwoDA::parse(&data).unwrap();
        assert_eq!(t.columns, ["label", "name"]);
        assert_eq!(t.row_labels, ["0", "1"]);
        assert_eq!(t.get(0, "name"), Some("38151"));
        assert_eq!(t.get(1, "label"), Some("0"));
        assert_eq!(t.get(1, "name"), Some("Backpack"));
    }

    #[test]
    fn binary_ignores_the_data_size_field() {
        let mut data = b"2DA V2.b\nvalue\t\0".to_vec();
        data.extend(1u32.to_le_bytes());
        data.extend(b"0\t");
        data.extend(0u16.to_le_bytes()); // the one cell's offset
        data.extend(0u16.to_le_bytes()); // data size, left 0 by a mod tool
        data.extend(b"po_pmhc01\x00");
        assert_eq!(TwoDA::parse(&data).unwrap().get(0, "value"), Some("po_pmhc01"));
    }

    #[test]
    fn writes_binary_that_reads_back() {
        let mut t = TwoDA::new(vec!["label".into(), "value".into()]);
        t.push_row("0", vec!["first".into(), "10".into()]);
        t.push_row("1", vec![String::new(), "10".into()]);
        t.push_row("2", vec!["last".into()]);
        let data = t.write().unwrap();
        let back = TwoDA::parse(&data).unwrap();
        assert_eq!((back.columns.clone(), back.row_labels.clone()), (t.columns.clone(), t.row_labels.clone()));
        assert_eq!(back.cells, t.cells);
        assert_eq!(back.get(2, "value"), None);
        assert_eq!(back.row(1), ["", "10"]);
        // Each distinct text once: "first", "10", "", "last".
        assert!(data.ends_with(b"first\x0010\x00\x00last\x00"));
    }

    #[test]
    fn text() {
        let data = b"2DA V2.0\n\n   label  name\n0  a  \"two words\"\n1  ****  x\n";
        let t = TwoDA::parse(data).unwrap();
        assert_eq!(t.rows(), 2);
        assert_eq!(t.get(0, "name"), Some("two words"));
        assert_eq!(t.get(1, "label"), None);
        assert_eq!(t.get(1, "name"), Some("x"));
    }
}
