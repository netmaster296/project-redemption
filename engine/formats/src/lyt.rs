//! LYT room layouts: which room models make up an area and where each is placed, plus the
//! swoop-track pieces, obstacles and door hooks. A room's index in `rooms` is how walkmesh
//! perimeter edges name the room on their other side.
//!
//! The text looks like this (the toolset's comment lines come before "beginlayout"):
//!
//! text
//! beginlayout
//! roomcount 2
//! 001EBO2 60.8 52.7 0.0
//! 001EBO3 72.5 50.0 0.0
//! trackcount 0
//! obstaclecount 0
//! doorhookcount 1
//! 001EBO3 door_01 0 66.65 48.7066 1.8898 1.0 0.0 0.0 0.0
//! donelayout
//!
//! CLYT::LoadLayout reads the sections in that fixed order, taking the count from
//! the second word of each section's first line, and stops early at "donelayout".
//!
//! `Layout::parse` is the game's reader, step for step (see `Scan` below): the resource is
//! copied into a zeroed buffer, and every line is read as the longest run without CR or LF
//! (`sscanf` with a negated set) into one line
//! buffer, then the cursor moves on by `strlen(line) + 2` (it assumes CRLF). Consequences the
//! port keeps: a blank line (or the end of the data) matches nothing, so the line buffer keeps
//! the PREVIOUS line and the cursor still jumps by that line's length plus two; LF-only files
//! land mid-line; "beginlayout" and "donelayout" must be the whole line (strcmp); a count is
//! `%*s%d` (second word's leading digits, a count <= 0 skips the section); an entry that stops
//! early keeps zeros (positions) or the default orientation (1,0,0,0) for the fields after
//! the last one scanned; resrefs are the first 16 characters, lower-cased (CResRef::operator=
//! ). `parse_lenient` is the older toolset-tolerant reader (LF, blank lines, padding).
//! What the engine leaves undefined (an uninitialised stack token, a name of 20+ characters
//! overrunning its 20-byte buffer, a read past the allocation) is an `Err` here.

use crate::{ResRef, Result, bad, text};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub rooms: Vec<Placement>,
    /// Swoop-race track pieces.
    pub tracks: Vec<Placement>,
    /// Swoop-race obstacles.
    pub obstacles: Vec<Placement>,
    pub door_hooks: Vec<DoorHook>,
}

/// A model placed in the area: for a room, `model` also names its walkmesh (.wok).
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub model: ResRef,
    pub position: [f32; 3],
}

/// A point in a room where the toolset placed a door.
#[derive(Clone, Debug, PartialEq)]
pub struct DoorHook {
    pub room: ResRef,
    pub name: String,
    /// Always 0 in the game's files.
    pub unknown: i32,
    pub position: [f32; 3],
    /// As written: (w, x, y, z).
    pub orientation: [f32; 4],
}

impl Layout {
    /// The older, toolset-tolerant reading (LF line ends, blank lines, padded keywords): NOT what the
    /// game does, which is `parse`. For files the engine cannot read.
    pub fn parse_lenient(data: &[u8]) -> Result<Layout> {
        let source = text::decode(data);
        let mut lines = source.lines().map(str::trim).filter(|l| !l.is_empty());
        if !lines.by_ref().any(|l| l == "beginlayout") {
            return Err(bad("LYT: no beginlayout line"));
        }
        let mut layout = Layout::default();
        for section in 0..4 {
            let Some(header) = lines.next() else { break };
            if header == "donelayout" {
                break;
            }
            let count: usize = header
                .split_whitespace()
                .nth(1)
                .and_then(|c| c.parse().ok())
                .ok_or_else(|| bad(format!("LYT: expected a section count, found {header:?}")))?;
            for _ in 0..count {
                let line = lines.next().ok_or_else(|| bad(format!("LYT: ends inside {header:?}")))?;
                let entry_error = || bad(format!("LYT: bad entry {line:?} under {header:?}"));
                let fields: Vec<&str> = line.split_whitespace().collect();
                let floats = |from: usize, n: usize| -> Option<Vec<f32>> {
                    fields.get(from..from + n)?.iter().map(|f| f.parse().ok()).collect()
                };
                if section < 3 {
                    let p = floats(1, 3).ok_or_else(entry_error)?;
                    let placement = Placement { model: ResRef::new(fields[0]), position: [p[0], p[1], p[2]] };
                    [&mut layout.rooms, &mut layout.tracks, &mut layout.obstacles][section].push(placement);
                } else {
                    let unknown = fields.get(2).and_then(|f| f.parse().ok()).ok_or_else(entry_error)?;
                    let v = floats(3, 7).ok_or_else(entry_error)?;
                    layout.door_hooks.push(DoorHook {
                        room: ResRef::new(fields[0]),
                        name: fields[1].to_string(),
                        unknown,
                        position: [v[0], v[1], v[2]],
                        orientation: [v[3], v[4], v[5], v[6]],
                    });
                }
            }
        }
        Ok(layout)
    }
}

/// C `isspace` in the "C" locale (the CRT's scanf skips these between conversions).
pub fn is_space(b: u8) -> bool {
    matches!(b, b' ' | 0x09..=0x0d)
}

/// The first `%s`: skip white space, take the non-space run. `None` when the text has none.
fn token(text: &[u8], from: usize) -> Option<(&[u8], usize)> {
    let start = from + text[from..].iter().position(|&b| !is_space(b))?;
    let end = start + text[start..].iter().position(|&b| is_space(b)).unwrap_or(text.len() - start);
    Some((&text[start..end], end))
}

/// `%d` as the 2010 CRT's `__input_l` reads it: white space, an optional sign, decimal digits (wrapping like
/// its unsigned accumulator); anything after the digits is left. `None` when no digit follows.
pub fn scan_int(text: &[u8], from: usize) -> Option<(i32, usize)> {
    let mut i = from + text[from..].iter().position(|&b| !is_space(b))?;
    let negative = text[i] == b'-';
    if text[i] == b'-' || text[i] == b'+' {
        i += 1;
    }
    let digits = text[i..].iter().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let value = text[i..i + digits].iter().fold(0u32, |v, &d| v.wrapping_mul(10).wrapping_add(u32::from(d - b'0')));
    Some(((if negative { value.wrapping_neg() } else { value }) as i32, i + digits))
}

/// `%f` as `__input_l` collects it: white space, `-` or `+`, digits, one `.` and
/// digits, then (only once a digit was seen) `e`/`E`, a sign and digits. Success needs one digit anywhere; no
/// `inf`/`nan` (the 2010 CRT has none). A dangling `e` is consumed and ignored by the conversion. The value is
/// the decimal string's nearest f32.
pub fn scan_float(text: &[u8], from: usize) -> Option<(f32, usize)> {
    let mut i = from + text[from..].iter().position(|&b| !is_space(b))?;
    let mut s = String::new();
    if text[i] == b'-' {
        s.push('-');
    }
    if text[i] == b'-' || text[i] == b'+' {
        i += 1;
    }
    let mut digits = 0;
    let run = |i: &mut usize, s: &mut String, digits: &mut usize| {
        while *i < text.len() && text[*i].is_ascii_digit() {
            s.push(text[*i] as char);
            *digits += 1;
            *i += 1;
        }
    };
    let mut int_part = String::new();
    run(&mut i, &mut int_part, &mut digits);
    s.push_str(if int_part.is_empty() { "0" } else { &int_part });
    if i < text.len() && text[i] == b'.' {
        i += 1;
        let mut frac = String::new();
        run(&mut i, &mut frac, &mut digits);
        s.push('.');
        s.push_str(if frac.is_empty() { "0" } else { &frac });
    }
    if digits == 0 {
        return None;
    }
    if i < text.len() && (text[i] == b'e' || text[i] == b'E') {
        i += 1;
        let mut exp = String::from("e");
        if i < text.len() && (text[i] == b'-' || text[i] == b'+') {
            if text[i] == b'-' {
                exp.push('-');
            }
            i += 1;
        }
        let mut exp_digits = 0;
        run(&mut i, &mut exp, &mut exp_digits);
        if exp_digits > 0 {
            s.push_str(&exp);
        }
    }
    Some((crt_round(&s, s.parse().ok()?), i))
}

/// The decimal digits of `s` (`[-]digits[.digits][e[-]digits]`) without leading or trailing zeros, and the
/// decimal exponent of the first of them: two spellings of one number give the same pair.
fn decimal_key(s: &str) -> (String, i64) {
    let s = s.trim_start_matches('-');
    let (mantissa, exp) = match s.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i64>().unwrap_or(0)),
        None => (s, 0),
    };
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let all = format!("{int}{frac}");
    let lead = all.len() - all.trim_start_matches('0').len();
    let digits = all.trim_matches('0').to_string();
    let shift = (int.len() as i64).saturating_sub(lead as i64).saturating_sub(1);
    (digits, shift.saturating_add(exp))
}

/// `__ld12tof` rounds the CRT's 80-bit value to an f32 by looking at the first dropped bit and at
/// the bits below it: round up only when the first is set AND a lower one is too, so a decimal that is EXACTLY
/// halfway between two f32s goes to the one nearer zero (round-half-even would pick the even one). `nearest`
/// is Rust's round-half-even parse; this moves it for exact halfway decimals (an integer above 2^24 such as
/// 16777217, or a 25-digit fraction). Decimals the CRT's 96-bit intermediate cannot hold exactly (more than
/// about 19 significant digits) can still differ by one ulp when they fall within about 2^-40 of a halfway
/// point: not reproduced.
fn crt_round(s: &str, nearest: f32) -> f32 {
    if !nearest.is_finite() || nearest == 0.0 {
        return nearest;
    }
    let bits = nearest.to_bits() & 0x7fff_ffff;
    let sign = nearest.to_bits() & 0x8000_0000;
    let key = decimal_key(s);
    let mid = |other: u32| (f64::from(f32::from_bits(bits)) + f64::from(f32::from_bits(other))) / 2.0;
    let is_mid = |m: f64| m > 0.0 && decimal_key(&format!("{m:.200e}")) == key;
    if bits > 0 && is_mid(mid(bits - 1)) {
        return f32::from_bits(sign | (bits - 1));
    }
    if bits < 0x7f7f_ffff && is_mid(mid(bits + 1)) {
        return nearest;
    }
    nearest
}

/// The cursor walk of LoadLayout: the buffer (data + four zero bytes, as the game's malloc(len + 4) +
/// memset + memcpy), the cursor `local_28` and the line buffer `local_1c`.
struct Scan {
    buf: Vec<u8>,
    pos: usize,
    line: Option<Vec<u8>>,
}

impl Scan {
    /// `sscanf(cursor, "%[^\r\n]", line)`: fills the line buffer only when at least one character matches;
    /// a blank line or the end of the data leaves the previous line there.
    fn read(&mut self) -> Result<()> {
        if self.pos >= self.buf.len() {
            return Err(bad("LYT: the game's cursor runs past its buffer"));
        }
        let rest = &self.buf[self.pos..];
        let n = rest.iter().position(|&b| matches!(b, b'\r' | b'\n' | 0)).unwrap_or(rest.len());
        if n > 0 {
            self.line = Some(rest[..n].to_vec());
        }
        Ok(())
    }

    fn line(&self) -> Result<&[u8]> {
        self.line.as_deref().ok_or_else(|| bad("LYT: the engine would scan its uninitialised line buffer"))
    }

    /// `cursor += strlen(line) + 2`.
    fn advance(&mut self) -> Result<()> {
        self.pos += self.line()?.len() + 2;
        Ok(())
    }

    /// `sscanf(line, "%*s%d", &count)` then the advance: a failed scan leaves the count at its constructor's 0.
    fn header(&mut self) -> Result<i32> {
        let line = self.line()?;
        let count = token(line, 0).and_then(|(_, end)| scan_int(line, end)).map_or(0, |(v, _)| v);
        self.advance()?;
        Ok(count)
    }
}

/// A `%s` token as the engine stores it: 20-byte stack buffers, so 20+ characters overrun (the stack check fails).
fn name_token(line: &[u8], from: usize) -> Result<(&[u8], usize)> {
    let (tok, end) =
        token(line, from).ok_or_else(|| bad("LYT: an entry with no name"))?;
    if tok.len() >= 20 {
        return Err(bad("LYT: a name of 20 or more characters overruns the game's 20-byte buffer"));
    }
    Ok((tok, end))
}

/// `%f` repeated: the floats read before the first failure; the rest keep `out`'s values.
fn floats_into(line: &[u8], mut at: usize, out: &mut [f32]) {
    for slot in out {
        match scan_float(line, at) {
            Some((v, next)) => {
                *slot = v;
                at = next;
            }
            None => break,
        }
    }
}

impl Layout {
    /// CLYT::LoadLayout, quirks included (see the module doc). `Err` where the game's behaviour is
    /// undefined or the resource would not load.
    pub fn parse(data: &[u8]) -> Result<Layout> {
        let mut buf = data.to_vec();
        buf.extend_from_slice(&[0; 4]);
        let mut scan = Scan { buf, pos: 0, line: None };
        // while (sscanf(cursor, line), !found) { if (line == "beginlayout") found = 1; cursor += strlen + 2 }
        let mut found = false;
        loop {
            scan.read()?;
            if found {
                break;
            }
            found = scan.line()? == b"beginlayout";
            scan.advance()?;
        }
        let mut layout = Layout::default();
        for section in 0..4 {
            if section > 0 {
                scan.read()?;
                if scan.line()? == b"donelayout" {
                    return Ok(layout);
                }
            }
            let count = scan.header()?;
            for _ in 0..count.max(0) {
                scan.read()?;
                let line = scan.line()?.to_vec();
                if section < 3 {
                    let (name, end) = name_token(&line, 0)?;
                    let mut p = [0.0f32; 3];
                    floats_into(&line, end, &mut p);
                    let placement = Placement { model: ResRef::from_bytes(&name[..name.len().min(16)]), position: p };
                    [&mut layout.rooms, &mut layout.tracks, &mut layout.obstacles][section].push(placement);
                } else {
                    let (room, end) = name_token(&line, 0)?;
                    let (name, end) = name_token(&line, end)?;
                    let (unknown, at) = scan_int(&line, end)
                        .ok_or_else(|| bad("LYT: a door hook with no integer"))?;
                    // position zeros, orientation (1, 0, 0, 0): the arrays' initial values
                    let mut v = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
                    floats_into(&line, at, &mut v);
                    layout.door_hooks.push(DoorHook {
                        room: ResRef::from_bytes(room),
                        name: text::decode(name),
                        unknown,
                        position: [v[0], v[1], v[2]],
                        orientation: [v[3], v[4], v[5], v[6]],
                    });
                }
                scan.advance()?;
            }
        }
        Ok(layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &[u8] = b"#MAXLAYOUT ASCII\r\nfiledependancy 001EBO.max\r\nbeginlayout\r\n   roomcount 2\r\n      001EBO2 60.8 52.7 0.0\r\n      001EBO3 72.5 50.0 -0.000562744\r\n   trackcount 0\r\n   obstaclecount 1\r\n      obst 1 2 3\r\n   doorhookcount 1\r\n      001EBO3 door_01 0 66.65 48.7066 1.8898 0.6 0.0 0.0 0.8\r\ndonelayout\r\n";

    #[test]
    fn sample() {
        let layout = Layout::parse(SAMPLE).unwrap();
        assert_eq!(layout.rooms.len(), 2);
        assert_eq!(layout.rooms[1].model.as_str(), "001ebo3");
        assert_eq!(layout.rooms[1].position, [72.5, 50.0, -0.000562744]);
        assert!(layout.tracks.is_empty());
        assert_eq!(layout.obstacles[0].position, [1.0, 2.0, 3.0]);
        let hook = &layout.door_hooks[0];
        assert_eq!((hook.room.as_str(), hook.name.as_str(), hook.unknown), ("001ebo3", "door_01", 0));
        assert_eq!(hook.orientation, [0.6, 0.0, 0.0, 0.8]);
    }

    #[test]
    fn lenient_reader_accepts_lf_and_blank_lines() {
        let layout = Layout::parse_lenient(b"beginlayout\nroomcount 1\n\n  a 1 2 3\ndonelayout\n").unwrap();
        assert_eq!(layout.rooms[0].position, [1.0, 2.0, 3.0]);
        assert!(layout.door_hooks.is_empty());
        // the engine cannot read it: each line advance is strlen + 2, so LF-only text lands mid-line
        assert!(Layout::parse(b"beginlayout\nroomcount 1\n  a 1 2 3\ndonelayout\n").is_err());
    }

    #[test]
    fn lenient_reader_rejects_malformed() {
        assert!(Layout::parse_lenient(b"roomcount 1\n a 1 2 3\n").is_err());
        assert!(Layout::parse_lenient(b"beginlayout\nroomcount x\n").is_err());
        assert!(Layout::parse_lenient(b"beginlayout\nroomcount 2\n a 1 2 3\n").is_err());
        assert!(Layout::parse_lenient(b"beginlayout\nroomcount 1\n a 1 2\ndonelayout\n").is_err());
    }

    #[test]
    fn blank_line_re_reads_the_previous_line() {
        // after the header the cursor sits on the blank line: sscanf matches nothing, the line buffer still
        // holds "roomcount 2" (11 chars) and the cursor jumps 13: into "b 4 5 6" at "4 5 6".
        let t = b"beginlayout\r\nroomcount 2\r\n\r\na 1 2 3\r\nb 4 5 6\r\ndonelayout\r\n";
        let l = Layout::parse(t).unwrap();
        assert_eq!(l.rooms.len(), 2);
        assert_eq!((l.rooms[0].model.as_str(), l.rooms[0].position), ("roomcount", [2.0, 0.0, 0.0]));
        assert_eq!((l.rooms[1].model.as_str(), l.rooms[1].position), ("4", [5.0, 6.0, 0.0]));
    }

    #[test]
    fn keywords_are_whole_lines() {
        for t in [&b"  beginlayout\r\nroomcount 0\r\ndonelayout\r\n"[..], b"beginlayout \r\nroomcount 0\r\ndonelayout\r\n", b"BEGINLAYOUT\r\n"] {
            assert!(Layout::parse(t).is_err(), "{:?}", String::from_utf8_lossy(t));
        }
        // a padded "donelayout" is not the end marker: it is read as the next section's header (no number: count 0)
        let l = Layout::parse(b"beginlayout\r\nroomcount 0\r\n donelayout\r\ntrackcount 0\r\nobstaclecount 0\r\ndoorhookcount 0\r\n").unwrap();
        assert!(l.rooms.is_empty() && l.door_hooks.is_empty());
    }

    #[test]
    fn counts_are_scanf_ints() {
        // "%*s%d": the second word's leading digits; a count <= 0 or no number skips the section
        let t = b"beginlayout\r\nroomcount 1abc\r\n a 1 2 3\r\ntrackcount -4\r\nobstaclecount\r\ndoorhookcount x\r\ndonelayout\r\n";
        let l = Layout::parse(t).unwrap();
        assert_eq!(l.rooms.len(), 1);
        assert!(l.tracks.is_empty() && l.obstacles.is_empty() && l.door_hooks.is_empty());
    }

    #[test]
    fn short_entries_keep_the_initial_values() {
        let t = b"beginlayout\r\nroomcount 3\r\n a 1 2\r\n b\r\n c x 5 6\r\ntrackcount 0\r\nobstaclecount 0\r\ndoorhookcount 2\r\n r h 7 1.5 -2\r\n r2 h2 -1 1 2 3 .5 1e1 2. 3e\r\n";
        let l = Layout::parse(t).unwrap();
        assert_eq!(l.rooms[0].position, [1.0, 2.0, 0.0]);
        assert_eq!(l.rooms[1].position, [0.0; 3]);
        assert_eq!(l.rooms[2].position, [0.0; 3]); // "x" is no float: the scan stops there
        let (h0, h1) = (&l.door_hooks[0], &l.door_hooks[1]);
        assert_eq!((h0.unknown, h0.position, h0.orientation), (7, [1.5, -2.0, 0.0], [1.0, 0.0, 0.0, 0.0]));
        assert_eq!((h1.unknown, h1.position, h1.orientation), (-1, [1.0, 2.0, 3.0], [0.5, 10.0, 2.0, 3.0]));
    }

    #[test]
    fn names_are_16_characters_lowercased_and_20_overrun() {
        let l = Layout::parse(b"beginlayout\r\nroomcount 1\r\n ABCDEFGHIJKLMNOPQRS 1 2 3\r\ndonelayout\r\n").unwrap();
        assert_eq!(l.rooms[0].model.as_str(), "abcdefghijklmnop");
        assert!(Layout::parse(b"beginlayout\r\nroomcount 1\r\n ABCDEFGHIJKLMNOPQRST 1 2 3\r\ndonelayout\r\n").is_err());
    }

    #[test]
    fn running_off_the_data_is_an_error_not_a_loop() {
        assert!(Layout::parse(b"").is_err());
        assert!(Layout::parse(b"beginlayout\r\nroomcount 1000000000\r\n a 1 2 3\r\n").is_err());
        assert!(Layout::parse(b"nothing here\r\n").is_err());
    }

    #[test]
    fn float_scan_matches_the_crt_grammar() {
        let f = |s: &str| scan_float(s.as_bytes(), 0);
        assert_eq!(f("60.8"), Some((60.8, 4)));
        assert_eq!(f("  -0.000562744x"), Some((-0.000562744, 14)));
        assert_eq!(f("1e2"), Some((100.0, 3)));
        assert_eq!(f("1e"), Some((1.0, 2)));
        assert_eq!(f("1.2.3"), Some((1.2, 3)));
        assert_eq!(f(".5"), Some((0.5, 2)));
        assert_eq!(f("5."), Some((5.0, 2)));
        assert_eq!(f("+7"), Some((7.0, 2)));
        assert_eq!(f("-"), None);
        assert_eq!(f("."), None);
        assert_eq!(f("inf"), None);
        assert_eq!(f("nan"), None);
        assert_eq!(f("e5"), None);
        // exact halfway decimals go toward zero (__ld12tof has no round-to-even): 16777217 lies between
        // 16777216 and 16777218, and Rust alone would pick 16777216 (even) for it but 16777219 -> 16777220
        assert_eq!(f("16777217"), Some((16777216.0, 8)));
        assert_eq!(f("16777219"), Some((16777218.0, 8)));
        assert_eq!(f("-16777219"), Some((-16777218.0, 9)));
        assert_eq!(f("6.558167e7").map(|r| r.0), Some(65581668.0));
        assert_eq!(f("16777217.01").map(|r| r.0), Some(16777218.0));
        assert_eq!(f("1.000000059604644775390625").map(|r| r.0), Some(1.0));
        assert_eq!(f("1.000000059604644775390626").map(|r| r.0), Some(1.0000001));
        assert_eq!(scan_int(b"x", 0), None);
        assert_eq!(scan_int(b" -12ab", 0), Some((-12, 4)));
        assert_eq!(scan_int(b"4294967297", 0), Some((1, 10))); // the CRT's accumulator wraps
        // Extreme negative/positive exponents must not overflow i64 in decimal_key.
        assert_eq!(f("0.1e-9223372036854775808").map(|r| r.0), Some(0.0));
        let _ = decimal_key("0.1e-9223372036854775808");
        let _ = decimal_key("123456.7e9223372036854775807");
    }
}
