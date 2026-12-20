//! A node's text as the game shows it: CSWSDialog::GetExoStringFromLocString asks
//! the node's CExoLocString for the player's language and the dialogue's language byte (the
//! PC speaker's gender), which falls back to the talk table's string for its strref
//! (CExoLocString::GetString). The CExoLocString is the one LoadDialogBase built:
//! ReadFieldCExoLocString's strref, then AddString for each substring in order.

use tsl_world::loc::{Loc, Talk};

use crate::model::LocText;

/// The CExoLocString LoadDialogBase leaves for a node's Text (None: no Text field, the default).
pub fn loc(text: Option<&LocText>, talk: &dyn Talk) -> Loc {
    let Some(text) = text else { return Loc::default() };
    let mut loc = Loc::new(text.strref);
    for (id, s) in &text.strings {
        loc.add_string(*id as i32 / 2, s, (*id % 2) as u8, talk);
    }
    loc
}

/// GetExoStringFromLocString: the text for `language` (0 English) and `gender` (the dialogue's
/// language byte).
pub fn get(text: Option<&LocText>, language: i32, gender: u8, talk: &dyn Talk) -> Vec<u8> {
    loc(text, talk).get_string(language, gender, talk)
}

/// CTlkTable::ParseStr on a text, with `token` answering a
/// named token and `custom` a custom one (None: "<UNRECOGNIZED TOKEN>"); a text that holds no
/// `<` or `{` comes back as it was. The skip flag stays clear: `tokens::parse_str`
/// runs the table's own token handler, whose StartCheck and StartAction set it.
pub fn parse_str(s: &[u8], token: &mut dyn FnMut(&[u8]) -> Option<Vec<u8>>, custom: &mut dyn FnMut(u32) -> Option<Vec<u8>>) -> Vec<u8> {
    struct Closures<'a> {
        token: &'a mut dyn FnMut(&[u8]) -> Option<Vec<u8>>,
        custom: &'a mut dyn FnMut(u32) -> Option<Vec<u8>>,
    }
    impl crate::tokens::Parse for Closures<'_> {
        fn skipping(&self) -> bool {
            false
        }
        fn clear_skip(&mut self) {}
        fn named(&mut self, name: &[u8]) -> Option<Vec<u8>> {
            (self.token)(name)
        }
        fn custom(&mut self, number: u32) -> Option<Vec<u8>> {
            (self.custom)(number)
        }
    }
    let end = s.iter().position(|&b| b == 0).unwrap_or(s.len());
    crate::tokens::parse_with(s, &mut Closures { token, custom }).unwrap_or_else(|| s[..end].to_vec())
}

/// text: ParseStr only for a text holding a `<` or a `{` (CExoString::Find).
pub fn parsed_for_reading(s: &[u8], token: &mut dyn FnMut(&[u8]) -> Option<Vec<u8>>, custom: &mut dyn FnMut(u32) -> Option<Vec<u8>>) -> Vec<u8> {
    if s.contains(&b'<') || s.contains(&b'{') { parse_str(s, token, custom) } else { s.to_vec() }
}

/// The text for display: Windows-1252 bytes as a String (the talk table's encoding).
pub fn display(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Table;

    impl Talk for Table {
        fn fetch(&self, strref: u32, _: u8) -> Vec<u8> {
            if strref == 5 { b"From the table".to_vec() } else { Vec::new() }
        }
    }

    fn parse(s: &str) -> String {
        let mut token = |name: &[u8]| (name == b"FullName").then(|| b"Meetra Surik".to_vec());
        let mut custom = |n: u32| (n == 12).then(|| b"twelve".to_vec());
        String::from_utf8(parse_str(s.as_bytes(), &mut token, &mut custom)).unwrap()
    }

    /// ParseStr's cases, as its loop takes them.
    #[test]
    fn parse_str_drops_comments_and_replaces_tokens() {
        assert_eq!(parse("plain text"), "plain text");
        assert_eq!(parse("{Gameplay Programmer: the Sith line up.}"), "");
        assert_eq!(parse("Before {a note} after"), "Before  after");
        assert_eq!(parse("a {{brace} and a <<bracket>"), "a {brace} and a <bracket>");
        assert_eq!(parse("Hello, <FullName>."), "Hello, Meetra Surik.");
        assert_eq!(parse("<FirstName>!"), "<UNRECOGNIZED TOKEN>!");
        assert_eq!(parse("[<CUSTOM12>]"), "[twelve]");
        // CUSTOM needs a digit after it; a non-digit, or a custom token nobody set, stays
        // unrecognized; "CUSTOM" alone is a named token.
        assert_eq!(parse("<CUSTOM1x>"), "<UNRECOGNIZED TOKEN>");
        assert_eq!(parse("<CUSTOM13>"), "<UNRECOGNIZED TOKEN>");
        assert_eq!(parse("<CUSTOM>"), "<UNRECOGNIZED TOKEN>");
        // An empty name: nothing looked up.
        assert_eq!(parse("x<>y"), "x<UNRECOGNIZED TOKEN>y");
        // Unterminated: the token's or the comment's start ends the text here.
        assert_eq!(parse("cut <FullName"), "cut <UNRECOGNIZED TOKEN>");
        assert_eq!(parse("cut {here"), "cut ");
        // A '}' or '>' outside one is kept.
        assert_eq!(parse("a } b > c"), "a } b > c");
        // parses only a text with '<' or '{'.
        assert_eq!(parsed_for_reading(b"a } b", &mut |_| None, &mut |_| None), b"a } b");
    }

    #[test]
    fn substrings_win_over_the_talk_table() {
        let t = LocText { strref: 5, strings: vec![(0, b"Own".to_vec())] };
        assert_eq!(get(Some(&t), 0, 0, &Table), b"Own");
        let t = LocText { strref: 5, strings: vec![] };
        assert_eq!(get(Some(&t), 0, 0, &Table), b"From the table");
        assert_eq!(get(None, 0, 0, &Table), b"");
    }
}
