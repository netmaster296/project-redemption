//! - GetNextToken skips a NUL before the token, then spaces only within the length but tabs
//! regardless of it; an opening quote isn't counted against the length, the closing one is.
//! - "DEFAULT: x" moves the reading position past x; "DEFAULT x" only shortens the length, so
//! the column names are then read from the DEFAULT line itself.
//! - Packed (V2.b) tables are parsed in place: tabs ending names and row labels become NULs
//! and offsets are kept as WORDs (wrapping past 64 KB).
//! - Text (V2.0) cells read past the end of a short row become the default; "****" is empty.
//!
//! What the game would do but Rust can't reproduce - read past the resource, or overflow its
//! 256-byte token buffer - makes the plan `Unusual`, and the caller leaves the load to the game.

use std::cell::Cell as Flag;

/// The game's token buffer (`char[256]` on Load2DArray's stack).
const TOKEN_BUFFER: usize = 256;

pub enum Plan {
    /// No column names: the game marks the table loaded, unloads it and returns 0.
    NoColumns,
    Packed(Packed),
    Text(Text),
}

/// A V2.b table: everything is an offset into the resource bytes.
pub struct Packed {
    pub default: Option<Vec<u8>>,
    pub columns: i32,
    /// : where the column names (and row labels) start.
    pub header: usize,
    /// : each column name's offset from `header`.
    pub column_offsets: Vec<u16>,
    /// as the DWORD after the names.
    pub rows: i32,
    /// : each row label's offset from `header`.
    pub row_offsets: Vec<u16>,
    /// The tabs (or NULs) ending names and labels, which become NULs.
    pub terminators: Vec<usize>,
    /// : the cells' WORD offsets (row-major).
    pub cell_offsets: usize,
    /// : the cell text the offsets point into.
    pub cell_text: usize,
}

/// A V2.0 table, copied into CExoStrings.
pub struct Text {
    pub default: Option<Vec<u8>>,
    /// lowercased.
    pub columns: Vec<Vec<u8>>,
    /// and. None: no rows, the game releases the resource and returns 1 without
    /// allocating either.
    pub rows: Option<Vec<Row>>,
}

pub struct Row {
    /// Lowercased.
    pub label: Vec<u8>,
    pub cells: Vec<TextCell>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum TextCell {
    /// The line ran out of tokens: a copy of the table's default.
    Default,
    /// "****".
    Empty,
    Value(Vec<u8>),
}

impl Plan {
    pub fn default(&self) -> Option<&[u8]> {
        match self {
            Plan::NoColumns => None,
            Plan::Packed(p) => p.default.as_deref(),
            Plan::Text(t) => t.default.as_deref(),
        }
    }
}

/// A reading position and the bytes left from it, as the game's (char *, DWORD) pairs.
#[derive(Clone, Copy)]
struct Cursor {
    at: usize,
    left: u32,
}

struct Reader<'a> {
    data: &'a [u8],
    unusual: Flag<Option<&'static str>>,
}

impl Reader<'_> {
    fn byte(&self, at: usize) -> u8 {
        match self.data.get(at) {
            Some(&b) => b,
            None => {
                self.flag("reads past the end of the resource");
                0
            }
        }
    }

    fn flag(&self, why: &'static str) {
        if self.unusual.get().is_none() {
            self.unusual.set(Some(why));
        }
    }

    /// GetNextToken: the next token and whether it counts (any characters taken, quotes
    /// included). An empty token when it doesn't.
    fn token(&self, c: &mut Cursor) -> (bool, Vec<u8>) {
        let mut token = Vec::new();
        if c.left == 0 {
            return (false, token);
        }
        let mut p = c.at;
        if self.byte(p) == 0 {
            p += 1;
        }
        let mut skipped: u32 = 0;
        loop {
            let b = self.byte(p);
            if (skipped < c.left && b == b' ') || b == b'\t' {
                p += 1;
                skipped = skipped.wrapping_add(1);
            } else {
                break;
            }
        }
        c.left = c.left.wrapping_sub(skipped);
        let mut taken: u32 = 0;
        if self.byte(p) == b'"' {
            p += 1;
            while taken < c.left && !matches!(self.byte(p), 0 | b'"') {
                token.push(self.byte(p));
                p += 1;
                taken += 1;
            }
            if self.byte(p) == b'"' {
                p += 1;
                taken += 1;
            }
        } else {
            while taken < c.left && !matches!(self.byte(p), 0 | b' ' | b'\t' | b'\n' | b'\r') {
                token.push(self.byte(p));
                p += 1;
                taken += 1;
            }
        }
        if token.len() >= TOKEN_BUFFER {
            self.flag("a token overflows the game's 256-byte buffer");
        }
        c.at = p;
        c.left = c.left.wrapping_sub(taken);
        (taken != 0, token)
    }

    /// SkipNewLines: past line breaks and lines of only spaces and tabs, leaving a line's
    /// indentation.
    fn skip_new_lines(&self, c: &mut Cursor) {
        let len = c.left;
        let mut p = c.at;
        let mut done: u32 = 0;
        let mut spaces_end: u32 = 0;
        loop {
            if done >= len || !matches!(self.byte(p), b'\n' | b'\r' | b' ' | b'\t') {
                break;
            }
            done = spaces_end;
            while done < len && matches!(self.byte(p), b'\n' | b'\r') {
                p += 1;
                done += 1;
            }
            spaces_end = done;
            while spaces_end < len && matches!(self.byte(p), b' ' | b'\t') {
                p += 1;
                spaces_end += 1;
            }
            if spaces_end == len {
                done = spaces_end;
                break;
            }
        }
        c.at += done as usize;
        c.left -= done;
    }

    /// findLineEnd: the length up to the first CR or LF (NULs don't stop it).
    fn line_end(&self, c: Cursor) -> u32 {
        let mut n = 0;
        while n < c.left && !matches!(self.byte(c.at + n as usize), b'\n' | b'\r') {
            n += 1;
        }
        n
    }

    /// From `at`, the length up to a tab or NUL (where the game puts its NUL).
    fn field_end(&self, at: usize) -> Option<usize> {
        self.data.get(at..)?.iter().position(|&b| b == b'\t' || b == 0)
    }
}

/// Plans Load2DArray for a resource whose 2DA bytes (after the 8-byte magic) are `data`
/// `packed` is CRes2DA (V2.b). Err when the game would read past `data` or overflow its
/// token buffer.
pub fn plan(data: &[u8], packed: bool) -> Result<Plan, &'static str> {
    let r = Reader { data, unusual: Flag::new(None) };
    let plan = plan_with(&r, packed);
    match r.unusual.get() {
        Some(why) => Err(why),
        None => plan,
    }
}

fn plan_with(r: &Reader, packed: bool) -> Result<Plan, &'static str> {
    let mut c = Cursor { at: 0, left: r.data.len() as u32 };
    r.skip_new_lines(&mut c);

    // An optional default value first.
    let first_line = r.line_end(c);
    let mut line = Cursor { at: c.at, left: first_line };
    let (_, first) = r.token(&mut line);
    let mut default = None;
    match first.to_ascii_uppercase().as_slice() {
        b"DEFAULT:" => {
            default = Some(r.token(&mut line).1);
            c.at = line.at;
            c.left = c.left.wrapping_sub(first_line);
        }
        b"DEFAULT" => {
            let (_, value) = r.token(&mut line);
            default = Some(match value.split_first() {
                Some((b':', [])) => r.token(&mut line).1,
                Some((b':', rest)) => rest.to_vec(),
                _ => value,
            });
            c.left = c.left.wrapping_sub(first_line);
        }
        _ => {}
    }
    r.skip_new_lines(&mut c);

    // The columns are the tokens on the next line.
    let mut line = Cursor { at: c.at, left: r.line_end(c) };
    let mut columns: i32 = 0;
    while r.token(&mut line).0 {
        columns += 1;
    }
    if columns < 1 {
        return Ok(Plan::NoColumns);
    }
    if packed { plan_packed(r, c.at, columns, default) } else { Ok(plan_text(r, c, columns as usize, default)) }
}

fn plan_packed(r: &Reader, header: usize, columns: i32, default: Option<Vec<u8>>) -> Result<Plan, &'static str> {
    const PAST_END: &str = "reads past the end of the resource";
    let mut k = 0usize;
    let mut terminators = Vec::new();
    let mut column_offsets = Vec::with_capacity(columns as usize);
    for _ in 0..columns {
        column_offsets.push(k as u16);
        k += r.field_end(header + k).ok_or(PAST_END)?;
        terminators.push(header + k);
        k += 1;
    }
    k += 1;
    let at = header + k;
    let rows = i32::from_le_bytes(r.data.get(at..at + 4).ok_or(PAST_END)?.try_into().unwrap_or_default());
    k += 4;
    // Each row needs a label byte and its cells' offsets; anything bigger is a broken file.
    if rows < 0 || rows as usize > r.data.len() {
        return Err("a row count past the end of the resource");
    }
    let mut row_offsets = Vec::with_capacity(rows as usize);
    for _ in 0..rows {
        row_offsets.push(k as u16);
        k += r.field_end(header + k).ok_or(PAST_END)?;
        terminators.push(header + k);
        k += 1;
    }
    let cell_offsets = header + k;
    let cells_len = (rows as usize).checked_mul(columns as usize).and_then(|n| n.checked_mul(2)).ok_or(PAST_END)?;
    let cell_text = cell_offsets + cells_len + 2;
    if cell_text > r.data.len() {
        return Err("cell offsets past the end of the resource");
    }
    Ok(Plan::Packed(Packed {
        default,
        columns,
        header,
        column_offsets,
        rows,
        row_offsets,
        terminators,
        cell_offsets,
        cell_text,
    }))
}

fn plan_text(r: &Reader, mut c: Cursor, columns: usize, default: Option<Vec<u8>>) -> Plan {
    // The names are read on from the reading position itself (not limited to the line); there
    // are as many as the count found, unless a quote runs over the line end.
    let mut names = Vec::with_capacity(columns);
    loop {
        let (more, name) = r.token(&mut c);
        if !more {
            break;
        }
        if names.len() == columns {
            r.flag("more column names than columns");
            break;
        }
        names.push(name.to_ascii_lowercase());
    }
    // Names the line didn't have stay empty CExoStrings.
    names.resize(columns, Vec::new());
    r.skip_new_lines(&mut c);

    let start = c;
    let mut count = 0usize;
    while c.left != 0 {
        let line = r.line_end(c);
        c.at += line as usize;
        c.left -= line;
        r.skip_new_lines(&mut c);
        count += 1;
    }
    if count == 0 {
        return Plan::Text(Text { default, columns: names, rows: None });
    }
    c = start;
    let mut rows = Vec::with_capacity(count);
    while c.left != 0 {
        let line = r.line_end(c);
        let mut row = c;
        let label = r.token(&mut row).1.to_ascii_lowercase();
        let cells = (0..columns)
            .map(|_| match r.token(&mut row) {
                (false, _) => TextCell::Default,
                (true, token) if token == b"****" => TextCell::Empty,
                (true, token) => TextCell::Value(token),
            })
            .collect();
        rows.push(Row { label, cells });
        c.at += line as usize;
        c.left -= line;
        r.skip_new_lines(&mut c);
    }
    Plan::Text(Text { default, columns: names, rows: Some(rows) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(source: &str) -> Text {
        match plan(source.as_bytes(), false) {
            Ok(Plan::Text(t)) => t,
            _ => panic!("not a text plan"),
        }
    }

    fn cells(row: &Row) -> Vec<&TextCell> {
        row.cells.iter().collect()
    }

    #[test]
    fn text_tables_read_like_the_game() {
        // As CRes2DA hands it over: past "2DA V2.0".
        let t = text("\r\n\r\n   Label  Name   Value\r\n0  first  \"two words\"  ****\r\n1 Second\r\n");
        assert_eq!(t.default, None);
        assert_eq!(t.columns, [b"label".to_vec(), b"name".to_vec(), b"value".to_vec()]);
        let rows = t.rows.unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].label, b"0");
        assert_eq!(
            cells(&rows[0]),
            [&TextCell::Value(b"first".to_vec()), &TextCell::Value(b"two words".to_vec()), &TextCell::Empty]
        );
        // A short row: the missing cells are the default.
        assert_eq!(cells(&rows[1]), [&TextCell::Value(b"Second".to_vec()), &TextCell::Default, &TextCell::Default]);
    }

    #[test]
    fn default_with_colon_moves_past_the_value() {
        let t = text("\nDEFAULT: 7\na b\n0 x y\n");
        assert_eq!(t.default.as_deref(), Some(&b"7"[..]));
        assert_eq!(t.columns, [b"a".to_vec(), b"b".to_vec()]);
        assert_eq!(t.rows.unwrap().len(), 1);
    }

    #[test]
    fn default_without_colon_keeps_the_line_as_column_names() {
        // The game only shortens the length: the DEFAULT line is read as the column names.
        let t = text("\nDEFAULT 7\na b\n0 x y\n");
        assert_eq!(t.default.as_deref(), Some(&b"7"[..]));
        assert_eq!(t.columns, [b"default".to_vec(), b"7".to_vec()]);
    }

    #[test]
    fn default_with_a_separate_colon() {
        let t = text("\nDEFAULT : 9\na\n0 x\n");
        assert_eq!(t.default.as_deref(), Some(&b"9"[..]));
        let t = text("\nDEFAULT :9\na\n0 x\n");
        assert_eq!(t.default.as_deref(), Some(&b"9"[..]));
    }

    #[test]
    fn no_rows_and_no_columns() {
        assert!(text("\na b\n").rows.is_none());
        assert!(matches!(plan(b"\n\n  \n", false), Ok(Plan::NoColumns)));
    }

    fn packed(names: &[u8], rows: &[&[u8]], cells: &[u16], strings: &[u8]) -> Vec<u8> {
        let mut data = b"\n".to_vec();
        data.extend(names);
        data.extend((rows.len() as u32).to_le_bytes());
        for label in rows {
            data.extend(*label);
        }
        for offset in cells {
            data.extend(offset.to_le_bytes());
        }
        data.extend((strings.len() as u16).to_le_bytes());
        data.extend(strings);
        data
    }

    #[test]
    fn packed_tables_are_offsets_into_the_resource() {
        let data = packed(b"label\tvalue\t\0", &[b"0\t", b"1\t"], &[0, 6, 9, 10], b"first\x0010\x00\x0020\x00");
        let Ok(Plan::Packed(p)) = plan(&data, true) else { panic!("not packed") };
        assert_eq!((p.columns, p.rows), (2, 2));
        assert_eq!(p.header, 1);
        assert_eq!(p.column_offsets, [0, 6]);
        assert_eq!(p.row_offsets, [17, 19]);
        assert_eq!(p.terminators, [6, 12, 19, 21]);
        assert_eq!(p.cell_offsets, 22);
        assert_eq!(p.cell_text, 32);
        // Parsing it again after the game NULed the tabs gives the same plan.
        let mut parsed = data.clone();
        for &at in &p.terminators {
            parsed[at] = 0;
        }
        let Ok(Plan::Packed(again)) = plan(&parsed, true) else { panic!("not packed") };
        assert_eq!((again.column_offsets, again.row_offsets, again.cell_text), (p.column_offsets, p.row_offsets, p.cell_text));
    }

    #[test]
    fn broken_packed_tables_are_left_to_the_game() {
        let data = packed(b"label\t\0", &[b"0\t"], &[0], b"x\0");
        assert!(plan(&data[..data.len() - 4], true).is_err());
        let mut huge = data.clone();
        huge[8..12].copy_from_slice(&0x7fff_ffffu32.to_le_bytes());
        assert!(plan(&huge, true).is_err());
    }
}
