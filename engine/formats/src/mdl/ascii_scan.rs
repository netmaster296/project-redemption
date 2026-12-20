//! `sscanf` is MSVC's: every conversion but `%c` skips white space (space and `\t`..`\r`) first, a
//! conversion that finds the end of the text before converting anything makes the call return -1
//! (EOF), a conversion that finds no number stops it with the count so far. Floats are read as the
//! CRT reads them (optional sign, digits, a point, digits, an exponent) and rounded once to the
//! nearest float.

/// `isspace` in the "C" locale.
pub fn is_space(b: u8) -> bool {
    b == b' ' || (9..=13).contains(&b)
}

/// A C string: the text up to its first NUL.
pub fn c_str(s: &[u8]) -> &[u8] {
    &s[..s.iter().position(|&b| b == 0).unwrap_or(s.len())]
}

/// advanceStringToWhitespace: past leading spaces and tabs only.
pub fn advance(s: &[u8]) -> &[u8] {
    let n = s.iter().take_while(|&&b| b == b' ' || b == b'\t').count();
    &s[n..]
}

/// firstword: the leading run of characters other than NUL, space, tab, LF and CR.
pub fn firstword(s: &[u8]) -> &[u8] {
    let n = s.iter().take_while(|&&b| !matches!(b, 0 | b' ' | b'\t' | b'\n' | b'\r')).count();
    &s[..n]
}

/// `_stricmp(a, b) == 0` over ASCII (the "C" locale's folding).
pub fn same(a: &[u8], b: &str) -> bool {
    a.eq_ignore_ascii_case(b.as_bytes())
}

/// `strncmp(line, word, strlen(word)) == 0`.
pub(super) fn starts(line: &[u8], word: &str) -> bool {
    line.starts_with(word.as_bytes())
}

/// The rest of a line after a keyword of `word`'s length (the game's `line + strlen(keyword)`).
pub fn after<'a>(line: &'a [u8], word: &str) -> &'a [u8] {
    &line[word.len().min(line.len())..]
}

/// A cursor over one `sscanf` call's text.
pub struct Scan<'a> {
    s: &'a [u8],
    pub at: usize,
}

impl<'a> Scan<'a> {
    pub fn new(s: &'a [u8]) -> Scan<'a> {
        Scan { s: c_str(s), at: 0 }
    }

    pub fn skip_space(&mut self) {
        while self.at < self.s.len() && is_space(self.s[self.at]) {
            self.at += 1;
        }
    }

    pub fn at_end(&self) -> bool {
        self.at >= self.s.len()
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.at).copied()
    }

    /// `%f` after the white space is skipped: None when no digit starts a number.
    pub fn float(&mut self) -> Option<f32> {
        let start = self.at;
        let mut text = String::new();
        if let Some(sign @ (b'+' | b'-')) = self.peek() {
            text.push(sign as char);
            self.at += 1;
        }
        let mut digits = 0;
        while let Some(d @ b'0'..=b'9') = self.peek() {
            text.push(d as char);
            self.at += 1;
            digits += 1;
        }
        if self.peek() == Some(b'.') {
            text.push('.');
            self.at += 1;
            while let Some(d @ b'0'..=b'9') = self.peek() {
                text.push(d as char);
                self.at += 1;
                digits += 1;
            }
        }
        if digits == 0 {
            self.at = start;
            return None;
        }
        if let Some(b'e' | b'E') = self.peek() {
            self.at += 1;
            let mut exponent = String::from("e");
            if let Some(sign @ (b'+' | b'-')) = self.peek() {
                exponent.push(sign as char);
                self.at += 1;
            }
            let mut exponent_digits = 0;
            while let Some(d @ b'0'..=b'9') = self.peek() {
                exponent.push(d as char);
                self.at += 1;
                exponent_digits += 1;
            }
            // The CRT keeps what it consumed; an exponent without digits adds nothing.
            if exponent_digits > 0 {
                text.push_str(&exponent);
            }
        }
        let text = if text.ends_with('.') && text.len() > 1 { format!("{text}0") } else { text };
        let text = text.strip_prefix('.').map_or(text.clone(), |t| format!("0.{t}"));
        let text = text.replacen("-.", "-0.", 1).replacen("+.", "+0.", 1);
        Some(text.parse::<f32>().unwrap_or(0.0))
    }

    /// `%d`: a decimal number wrapped to 32 bits, None when no digit follows the sign.
    pub fn int(&mut self) -> Option<i32> {
        let start = self.at;
        let negative = match self.peek() {
            Some(b'-') => {
                self.at += 1;
                true
            }
            Some(b'+') => {
                self.at += 1;
                false
            }
            _ => false,
        };
        let mut value: u32 = 0;
        let mut digits = 0;
        while let Some(d @ b'0'..=b'9') = self.peek() {
            value = value.wrapping_mul(10).wrapping_add(u32::from(d - b'0'));
            self.at += 1;
            digits += 1;
        }
        if digits == 0 {
            self.at = start;
            return None;
        }
        Some(if negative { value.wrapping_neg() as i32 } else { value as i32 })
    }

    /// `%s`: the run of characters that aren't white space.
    pub fn word(&mut self) -> &'a [u8] {
        let start = self.at;
        while self.at < self.s.len() && !is_space(self.s[self.at]) {
            self.at += 1;
        }
        &self.s[start..self.at]
    }
}

/// One conversion of a format.
#[derive(Clone, Copy, PartialEq)]
pub enum Conv {
    F,
    D,
    S,
    /// ` %c`: one character after white space.
    C,
}

/// A converted value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    F(f32),
    D(i32),
    S(Vec<u8>),
    C(u8),
}

/// `sscanf(text, format)` for formats that are conversions separated by spaces: the call's return
/// value and the values converted, in order.
pub fn sscanf(text: &[u8], format: &[Conv]) -> (i32, Vec<Value>) {
    let mut scan = Scan::new(text);
    let mut values = Vec::new();
    for &conv in format {
        scan.skip_space();
        if scan.at_end() {
            return (if values.is_empty() { -1 } else { values.len() as i32 }, values);
        }
        let value = match conv {
            Conv::F => scan.float().map(Value::F),
            Conv::D => scan.int().map(Value::D),
            Conv::S => Some(Value::S(scan.word().to_vec())),
            Conv::C => {
                let c = scan.s[scan.at];
                scan.at += 1;
                Some(Value::C(c))
            }
        };
        match value {
            Some(v) => values.push(v),
            None => return (values.len() as i32, values),
        }
    }
    (values.len() as i32, values)
}

/// `sscanf(text, "%f %f ...")` with `n` conversions, written into `out` as the CRT writes them
/// (the values not converted keep what they held); returns the call's value.
pub fn floats_into(text: &[u8], out: &mut [f32]) -> i32 {
    let format = vec![Conv::F; out.len()];
    let (count, values) = sscanf(text, &format);
    for (slot, value) in out.iter_mut().zip(values) {
        if let Value::F(v) = value {
            *slot = v;
        }
    }
    count
}

/// Parse_Vector: `%f %f %f` into a vector, keeping what isn't converted.
pub fn parse_vector(text: &[u8], out: &mut [f32; 3]) {
    floats_into(text, out);
}

/// : `%f`.
pub fn parse_float(text: &[u8], out: &mut f32) {
    let mut v = [*out];
    floats_into(text, &mut v);
    *out = v[0];
}

/// : `%s` into a name; a call that converts nothing (0) empties it, one that meets
/// the end of the text (-1) leaves it.
pub fn parse_name(text: &[u8], out: &mut Vec<u8>) {
    let (count, values) = sscanf(text, &[Conv::S]);
    match (count, values.first()) {
        (1, Some(Value::S(s))) => *out = s.clone(),
        (0, _) => out.clear(),
        _ => {}
    }
}

/// : `%d`, or the word TRUE (1) or FALSE (0) in any case; anything else leaves it.
pub fn parse_int(text: &[u8], out: &mut i32) {
    let (count, values) = sscanf(text, &[Conv::D]);
    if count == 1 {
        if let Some(Value::D(v)) = values.first() {
            *out = *v;
        }
        return;
    }
    if count == 0 {
        let (_, words) = sscanf(text, &[Conv::S]);
        if let Some(Value::S(word)) = words.first() {
            if same(word, "TRUE") {
                *out = 1;
            }
            if same(word, "FALSE") {
                *out = 0;
            }
        }
    }
}

/// : `%d` stored as a WORD (the low 16 bits; unchanged bits when nothing converts are
/// the stack's, taken here as the field's).
pub fn parse_word(text: &[u8], out: &mut u16) {
    if let (1, values) = sscanf(text, &[Conv::D])
        && let Some(Value::D(v)) = values.first()
    {
        *out = *v as u16;
    }
}

/// Parse_bool: the word true, false, 1 or 0 in any case; anything else leaves it.
pub fn parse_bool(text: &[u8], out: &mut bool) {
    let (_, words) = sscanf(text, &[Conv::S]);
    let Some(Value::S(word)) = words.first() else { return };
    if same(word, "true") || same(word, "1") {
        *out = true;
    }
    if same(word, "false") || same(word, "0") {
        *out = false;
    }
}

#[inline]
pub(super) fn w(x: f32) -> f64 {
    f64::from(x)
}

#[inline]
pub(super) fn r(x: f64) -> f32 {
    x as f32
}

/// vector_magnitude: the squares' sum as a float, its root as a float.
pub(super) fn magnitude(v: [f32; 3]) -> f32 {
    let squares = r((w(v[0]) * w(v[0]) + w(v[1]) * w(v[1])) + w(v[2]) * w(v[2]));
    r(w(squares).sqrt())
}

/// Quaternion::Quaternion(axis, angle) as (w, x, y, z): the identity for a zero angle
/// else the axis normalized (normalize : each part times `1 / |axis|` as a float, (1, 0, 0)
/// below 1e-9), w the float cosine of half the angle, the axis times the float sine.
pub(super) fn axis_angle(axis: [f32; 3], angle: f32) -> [f32; 4] {
    if angle == 0.0 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let length = magnitude(axis);
    let unit = if length >= 1e-9 {
        let inverse = r(1.0 / w(length));
        axis.map(|c| r(w(inverse) * w(c)))
    } else {
        [1.0, 0.0, 0.0]
    };
    let half = w(angle) / 2.0;
    let cos = r(half.cos());
    let sin = r(half.sin());
    [cos, r(w(sin) * w(unit[0])), r(w(sin) * w(unit[1])), r(w(sin) * w(unit[2]))]
}

/// : an orientation line `x y z angle` as (w, x, y, z); a zero axis is the identity.
/// The angle the line doesn't give is the stack's (taken as 0 here: the identity).
pub(super) fn parse_orientation(text: &[u8]) -> [f32; 4] {
    let mut v = [0.0f32; 4];
    floats_into(text, &mut v);
    if v[0] == 0.0 && v[1] == 0.0 && v[2] == 0.0 {
        [1.0, 0.0, 0.0, 0.0]
    } else {
        axis_angle([v[0], v[1], v[2]], v[3])
    }
}

/// An AurKey<float[10]> (44 bytes): up to ten values and the number `sscanf` returned.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AurKey {
    pub v: [f32; 10],
    pub count: i32,
}

/// Parse_AurGenericKey: up to ten floats into the key (the rest kept); five values
/// are a time and an axis-angle, turned into the quaternion (x, y, z, w) after the time.
pub(super) fn parse_key(text: &[u8], key: &mut AurKey) {
    key.count = floats_into(text, &mut key.v);
    if key.count == 5 {
        let [qw, x, y, z] = axis_angle([key.v[1], key.v[2], key.v[3]], key.v[4]);
        key.v[1] = x;
        key.v[2] = y;
        key.v[3] = z;
        key.v[4] = qw;
    }
}

/// A face line's record: the
/// position indices, the smoothing groups, the texture-coordinate indices of the four sets (the
/// line gives the first set's; the others come from texindices1..3 or the lightmap rule), the
/// material, and the per-corner normal indices the finishing fills.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AsciiFace {
    pub v: [i32; 3],
    pub group: u32,
    pub tv: [i32; 12],
    pub material: i32,
    pub normal: [i32; 3],
}

pub fn face_list_add(list: &mut Vec<AsciiFace>, face: AsciiFace) {
    list.push(face);
}

/// : `%d %d %d %d %d %d %d %d` into the positions, the group, the first set's
/// coordinates and the material. the engine allocates the three arrays afresh for each line (their
/// unconverted entries are the heap's leftovers; zero here); the group and material keep their values.
pub(super) fn parse_face(text: &[u8], face: &mut AsciiFace) {
    let (_, values) = sscanf(text, &[Conv::D; 8]);
    let ints: Vec<i32> = values.iter().map(|v| if let Value::D(d) = v { *d } else { 0 }).collect();
    face.v = [0; 3];
    face.tv = [0; 12];
    face.normal = [0; 3];
    for (i, &d) in ints.iter().enumerate() {
        match i {
            0..=2 => face.v[i] = d,
            3 => face.group = d as u32,
            4..=6 => face.tv[i - 4] = d,
            _ => face.material = d,
        }
    }
}

/// A skin vertex's weights line: up to four bone
/// names and weights. Names past the line's are "ROOT" with weight 0; the first name is the fresh
/// buffer's bytes and the first weight the element's own when the line has none: the heap's in
/// a counted list (0 here), the previous element's in the endlist form, which copies it ( is
/// the one weight the parser doesn't set). `count` is the converted values over two.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkinWeight {
    pub bones: [String; 4],
    pub weights: [f32; 4],
    pub count: i32,
}

pub(super) fn parse_weights(text: &[u8], out: &mut SkinWeight) {
    let format = [Conv::S, Conv::F, Conv::S, Conv::F, Conv::S, Conv::F, Conv::S, Conv::F];
    let (count, values) = sscanf(text, &format);
    let mut weight = SkinWeight {
        bones: [String::new(), "ROOT".into(), "ROOT".into(), "ROOT".into()],
        weights: [out.weights[0], 0.0, 0.0, 0.0],
        count: 0,
    };
    for (i, value) in values.into_iter().enumerate() {
        match value {
            Value::S(s) => weight.bones[i / 2] = crate::text::decode(&s),
            Value::F(f) => weight.weights[i / 2] = f,
            _ => {}
        }
    }
    // C's division truncates toward zero: -1 / 2 is 0.
    weight.count = count / 2;
    *out = weight;
}

/// Parse<char[32]>: an event line `time name`.
pub(super) fn parse_event(text: &[u8]) -> (f32, Vec<u8>) {
    let mut scan = Scan::new(text);
    scan.skip_space();
    let time = scan.float().unwrap_or(0.0);
    let rest = advance(&text[scan.at.min(text.len())..]);
    let mut name = Vec::new();
    parse_name(rest, &mut name);
    (time, name)
}
