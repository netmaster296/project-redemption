//! CTlkTable::ParseStr: a talk table string's <tokens> and {comments}.
//!
//! - `<<` and `{{` are a literal `<` / `{`.
//! - `<name>` becomes the token's value: `<CUSTOMnn>` (7+ characters, "CUSTOM" then digits)
//! the custom token nn, anything else the StringTokens.2da token of that name. A token that
//! isn't set reads "<UNRECOGNIZED TOKEN>", and so does an unterminated `<...`.
//! - `{...}` is dropped.
//! - While the table's skip flag is set - tokens such as the gender conditionals set
//! and clear it - plain text is dropped, but token values are still added.
//! - A string without any of these is left as it is (not even reassigned).
//!
//! An unterminated `<` or `{` makes the game read on past the string's NUL; Rust reads NULs
//! there (and says so), which is what the game sees unless the heap byte after happens not
//! to be 0.

/// What a token's text comes from.
pub trait Tokens {
    /// The table's skip flag, as it is now.
    fn skipping(&mut self) -> bool;
    /// `<CUSTOMnn>`: custom token `number`'s text, if it is set.
    fn custom(&mut self, number: u32) -> Option<Vec<u8>>;
    /// `<name>`: the named token's value, if StringTokens.2da has it.
    fn named(&mut self, name: &[u8]) -> Option<Vec<u8>>;
}

pub const UNRECOGNIZED: &[u8] = b"<UNRECOGNIZED TOKEN>";

#[derive(Debug, PartialEq, Eq)]
pub struct Parsed {
    /// None: the string is left alone.
    pub text: Option<Vec<u8>>,
    /// The game would have read past the string's end.
    pub past_end: bool,
}

/// `text` is the string up to its NUL.
pub fn parse(text: &[u8], tokens: &mut impl Tokens) -> Parsed {
    let at = |i: usize| text.get(i).copied().unwrap_or(0);
    let mut out = Vec::new();
    // Where the plain text not yet added starts.
    let mut segment = 0usize;
    let mut i = 0usize;
    let mut past_end = false;
    loop {
        if i > text.len() {
            past_end = true;
            break;
        }
        match at(i) {
            0 => break,
            b'<' if at(i + 1) == b'<' => {
                i += 1;
                plain(&mut out, text, tokens.skipping(), segment, i);
                segment = i + 1;
            }
            b'<' => {
                plain(&mut out, text, tokens.skipping(), segment, i);
                let mut value = UNRECOGNIZED.to_vec();
                let name_start = i + 1;
                i += 1;
                while at(i) != 0 && at(i) != b'>' {
                    i += 1;
                }
                if at(i) == b'>' && name_start < i {
                    let name = &text[name_start..i];
                    if name.len() >= 7 && name.starts_with(b"CUSTOM") {
                        // The digits from the last one back; anything else voids it.
                        let mut number: i32 = 0;
                        let mut scale: i32 = 1;
                        for &c in name[6..].iter().rev() {
                            if !c.is_ascii_digit() {
                                number = -1;
                                break;
                            }
                            number = number.wrapping_add(((c - b'0') as i32).wrapping_mul(scale));
                            scale = scale.wrapping_mul(10);
                        }
                        if number != -1
                            && let Some(custom) = tokens.custom(number as u32)
                        {
                            value = custom;
                        }
                    } else if let Some(named) = tokens.named(name) {
                        value = named;
                    }
                }
                segment = i + 1;
                out.extend_from_slice(&value);
            }
            b'{' if at(i + 1) == b'{' => {
                i += 1;
                plain(&mut out, text, tokens.skipping(), segment, i);
                segment = i + 1;
            }
            b'{' => {
                plain(&mut out, text, tokens.skipping(), segment, i);
                i += 1;
                while at(i) != 0 && at(i) != b'}' {
                    i += 1;
                }
                segment = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if segment == 0 {
        return Parsed { text: None, past_end };
    }
    if segment < i && !tokens.skipping() {
        let rest = text.get(segment..).unwrap_or_default();
        out.extend_from_slice(&rest[..rest.iter().position(|&b| b == 0).unwrap_or(rest.len())]);
    }
    Parsed { text: Some(out), past_end }
}

/// Adds the plain text from `from` to `to` unless the skip flag is set.
fn plain(out: &mut Vec<u8>, text: &[u8], skipping: bool, from: usize, to: usize) {
    if !skipping && from < to {
        out.extend_from_slice(&text[from.min(text.len())..to.min(text.len())]);
    }
}

/// CResGFFFieldIDHash::Hash: a CRC over up to `name.len` characters (stopping at
/// a NUL), with the game's 256-entry table, no initial or final inversion.
pub fn hash(table: &[u32; 256], name: &[u8]) -> u32 {
    let mut crc = 0u32;
    for &c in name.iter().take_while(|&&c| c != 0) {
        crc = (crc >> 8) ^ table[((c as u32 ^ crc) & 0xff) as usize];
    }
    crc
}

/// The binary search ParseStr and SetCustomToken use on tables sorted by a DWORD key: the
/// index of an entry whose key is `key`.
pub fn search(count: u32, key_at: impl Fn(u32) -> u32, key: u32) -> Option<u32> {
    let (mut low, mut high) = (0u32, count);
    while low < high {
        let middle = (low + high) >> 1;
        let found = key_at(middle);
        if found > key {
            high = middle;
        } else if found < key {
            low = middle + 1;
        } else {
            return Some(middle);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tokens as a test sets them up: custom tokens, named values, and names that set or clear
    /// the skip flag (as the gender tokens do).
    struct Fake {
        skip: bool,
        custom: Vec<(u32, &'static str)>,
        named: Vec<(&'static str, &'static str)>,
        asked: Vec<String>,
    }

    impl Fake {
        fn new() -> Fake {
            Fake {
                skip: false,
                custom: vec![(0, "zero"), (12, "twelve"), (2, "")],
                named: vec![("FirstName", "Meetra"), ("FullName", "Meetra Surik"), ("boy/girl", "girl")],
                asked: Vec::new(),
            }
        }
    }

    impl Tokens for Fake {
        fn skipping(&mut self) -> bool {
            self.skip
        }
        fn custom(&mut self, number: u32) -> Option<Vec<u8>> {
            self.custom.iter().find(|c| c.0 == number).map(|c| c.1.as_bytes().to_vec())
        }
        fn named(&mut self, name: &[u8]) -> Option<Vec<u8>> {
            let name = String::from_utf8_lossy(name).into_owned();
            self.asked.push(name.clone());
            match name.as_str() {
                "SkipOn" => {
                    self.skip = true;
                    Some(Vec::new())
                }
                "SkipOff" => {
                    self.skip = false;
                    Some(Vec::new())
                }
                _ => self.named.iter().find(|n| n.0 == name).map(|n| n.1.as_bytes().to_vec()),
            }
        }
    }

    fn run(text: &str) -> Option<String> {
        let parsed = parse(text.as_bytes(), &mut Fake::new());
        parsed.text.map(|t| String::from_utf8(t).unwrap())
    }

    #[test]
    fn plain_strings_are_left_alone() {
        assert_eq!(run("Hello there."), None);
        assert_eq!(run(""), None);
        assert_eq!(run("a > b, c } d"), None);
    }

    #[test]
    fn tokens_are_replaced() {
        assert_eq!(run("Hello, <FirstName>!").as_deref(), Some("Hello, Meetra!"));
        assert_eq!(run("<FullName>").as_deref(), Some("Meetra Surik"));
        assert_eq!(run("You're a <boy/girl>.").as_deref(), Some("You're a girl."));
        assert_eq!(run("<Nobody> came").as_deref(), Some("<UNRECOGNIZED TOKEN> came"));
        assert_eq!(run("<>x").as_deref(), Some("<UNRECOGNIZED TOKEN>x"));
    }

    #[test]
    fn custom_tokens() {
        assert_eq!(run("<CUSTOM12> and <CUSTOM0>").as_deref(), Some("twelve and zero"));
        assert_eq!(run("[<CUSTOM2>]").as_deref(), Some("[]"));
        assert_eq!(run("<CUSTOM99>").as_deref(), Some("<UNRECOGNIZED TOKEN>"));
        // Not digits: unrecognized, and never looked up by name.
        let mut fake = Fake::new();
        let parsed = parse(b"<CUSTOM1a>", &mut fake);
        assert_eq!(parsed.text.as_deref(), Some(UNRECOGNIZED));
        assert!(fake.asked.is_empty());
        // "CUSTOM" alone is shorter than 7: a named token.
        let mut fake = Fake::new();
        parse(b"<CUSTOM>", &mut fake);
        assert_eq!(fake.asked, ["CUSTOM"]);
    }

    #[test]
    fn doubled_brackets_are_literal() {
        assert_eq!(run("a << b").as_deref(), Some("a < b"));
        assert_eq!(run("{{x}").as_deref(), Some("{x}"));
        assert_eq!(run("<<<FirstName>").as_deref(), Some("<Meetra"));
    }

    #[test]
    fn comments_are_dropped() {
        assert_eq!(run("Yes. {Smiles} Go.").as_deref(), Some("Yes.  Go."));
        assert_eq!(run("{[Persuade]} Please.").as_deref(), Some(" Please."));
    }

    #[test]
    fn skipping_drops_plain_text_but_not_values() {
        assert_eq!(run("a<SkipOn>b<FirstName>c<SkipOff>d").as_deref(), Some("aMeetrad"));
        // Still set at the end: the rest is dropped too.
        assert_eq!(run("a<SkipOn>tail").as_deref(), Some("a"));
    }

    #[test]
    fn unterminated_brackets_read_past_the_end() {
        let parsed = parse(b"Hi <FirstName", &mut Fake::new());
        assert_eq!(parsed.text.as_deref(), Some(&b"Hi <UNRECOGNIZED TOKEN>"[..]));
        assert!(parsed.past_end);
        let parsed = parse(b"Hi {note", &mut Fake::new());
        assert_eq!(parsed.text.as_deref(), Some(&b"Hi "[..]));
        assert!(parsed.past_end);
        assert!(!parse(b"<FirstName> ok", &mut Fake::new()).past_end);
    }

    #[test]
    fn hash_is_the_reflected_crc() {
        let table = crc_table();
        // The CRC-32 table without the inversions: "a" is table[0x61].
        assert_eq!(hash(&table, b"a"), table[0x61]);
        assert_eq!(hash(&table, b"ab\0cd"), hash(&table, b"ab"));
        assert_eq!(hash(&table, b""), 0);
    }

    #[test]
    fn search_finds_keys() {
        let keys = [1u32, 4, 9, 16, 25];
        for (i, &k) in keys.iter().enumerate() {
            assert_eq!(search(5, |j| keys[j as usize], k), Some(i as u32));
        }
        assert_eq!(search(5, |j| keys[j as usize], 5), None);
        assert_eq!(search(0, |_| 0, 0), None);
    }

    pub fn crc_table() -> [u32; 256] {
        let mut table = [0u32; 256];
        for (i, entry) in table.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *entry = c;
        }
        table
    }
}
