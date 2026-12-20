//! The text the pad's panels use, and the files it comes from: `override/gamepad.txt` (the radial
//! menu's eight labels, five languages one after the other) and `override/custom.txt` (Aspyr's own
//! strings, eleven per language), read as the engine reads them, plus the button glyph the HUD puts in
//! front of a button text.
//!
//! - / : the two lookups, each reading its file once on first use
//! (stride 11 and 8).

/// Strides of the two files' languages.
pub const CUSTOM_STRIDE: usize = 11;
pub const GAMEPAD_STRIDE: usize = 8;

/// : UTF-8 to Latin-1 for the two-byte forms. A byte below 0xc0 is copied; from 0xc0 up
/// the byte and the next make `lead << 6 | next & 0x3f`, stored as a byte. A lead byte at the end of
/// the string takes the terminator as its second byte (and the engine then reads on past it; here the
/// string ends there).
pub fn latin1_from_utf8(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() && input[i] != 0 {
        let b = input[i];
        if b < 0xc0 {
            out.push(b);
        } else {
            i += 1;
            let next = input.get(i).copied().unwrap_or(0);
            out.push((u32::from(b) << 6 | u32::from(next) & 0x3f) as u8);
            if next == 0 {
                break;
            }
        }
        i += 1;
    }
    out
}

/// What fgets(buffer, 0x200, file) takes from `data` at `at`: up to 511 bytes, through a line feed.
fn fgets(data: &[u8], at: usize) -> &[u8] {
    let rest = &data[at..];
    let limit = rest.len().min(511);
    match rest[..limit].iter().position(|&b| b == b'\n') {
        Some(n) => &rest[..=n],
        None => &rest[..limit],
    }
}

/// over the bytes of a file: the entries it pushes. `convert` is its third argument
/// (both files pass 1); without it the line goes on as `fgets` gave it, line end and all.
pub fn read_entries(data: &[u8], convert: bool) -> Vec<Vec<u8>> {
    let mut entries = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let line = fgets(data, at);
        at += line.len();
        // The buffer is a C string: it ends at a NUL byte.
        let line = &line[..line.iter().position(|&b| b == 0).unwrap_or(line.len())];
        let mut start = 0;
        if line.first() == Some(&0xef) {
            start += 1;
        }
        if line.get(start) == Some(&0xbb) {
            start += 1;
        }
        if line.get(start) == Some(&0xbf) {
            start += 1;
        }
        let line = &line[start..];
        if !convert {
            entries.push(line.to_vec());
            continue;
        }
        let mut text = latin1_from_utf8(line);
        // strstr(p, "\\n"): the backslash becomes a line feed and the n goes.
        let mut from = 0;
        while let Some(found) = text[from..].windows(2).position(|w| w == b"\\n") {
            let p = from + found;
            text.remove(p + 1);
            text[p] = b'\n';
            from = p;
        }
        while matches!(text.last(), Some(b'\r' | b'\n')) {
            text.pop();
        }
        entries.push(text);
    }
    entries
}

/// The language the Steam client reports, as the engine turns it into an index ( local
/// also ios_help's texture suffix): "rench" 1, "talian" 2, "erman" 3, "panish" 4, anything else 0.
/// gives "english" when Steam has no answer.
pub fn language_index(steam_language: &str) -> usize {
    let name = steam_language.as_bytes();
    let has = |needle: &[u8]| name.windows(needle.len()).any(|w| w == needle);
    if has(b"rench") {
        1
    } else if has(b"talian") {
        2
    } else if has(b"erman") {
        3
    } else if has(b"panish") {
        4
    } else {
        0
    }
}

pub fn texture_suffix(language: usize) -> &'static str {
    ["eng", "fre", "ita", "ger", "spa"].get(language).copied().unwrap_or("eng")
}

/// A strings file with lookup.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Strings {
    pub entries: Vec<Vec<u8>>,
    pub stride: usize,
}

impl Strings {
    /// : read the file's bytes (None: no file, an empty list).
    pub fn load(data: Option<&[u8]>, stride: usize) -> Strings {
        Strings { entries: data.map(|d| read_entries(d, true)).unwrap_or_default(), stride }
    }

    /// for the language the Steam client reports: entries[language * stride +
    /// index] when that is inside the list (an unsigned compare: a huge index is outside), else "".
    pub fn text(&self, steam_language: &str, index: u32) -> &[u8] {
        let at = (language_index(steam_language) as u32).wrapping_mul(self.stride as u32).wrapping_add(index) as usize;
        self.entries.get(at).map_or(&[][..], |e| e.as_slice())
    }
}

/// : the glyph that goes before a button's text (character codes 0x10.. 0x14 of the
/// game's font, then a space) for the button letter the HUD uses: 'a' 0x10, 'b' 0x11, 'd' 0x14
/// 'x' 0x12, 'y' 0x13; any other letter has none.
pub fn glyph(button: u8) -> &'static str {
    match button {
        b'a' => "\u{10} ",
        b'b' => "\u{11} ",
        b'd' => "\u{14} ",
        b'x' => "\u{12} ",
        b'y' => "\u{13} ",
        _ => "",
    }
}

/// : the glyph and then the text.
pub fn with_glyph(text: &str, button: u8) -> String {
    format!("{}{}", glyph(button), text)
}

/// picture for a button letter (the Aspyr custom-button icon, 48 by 48): the Xbox
/// set, or the PlayStation set (a "ps" after the letter) when the pad is one.
pub fn button_icon(button: u8, playstation: bool) -> Option<&'static str> {
    Some(match (button, playstation) {
        (0x61, false) => "cus_button_a",
        (0x62, false) => "cus_button_b",
        (0x78, false) => "cus_button_x",
        (0x79, false) => "cus_button_y",
        (0x61, true) => "cus_button_aps",
        (0x62, true) => "cus_button_bps",
        (0x78, true) => "cus_button_xps",
        (0x79, true) => "cus_button_yps",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// : 0xc3 0xa9 is e-acute: 0xc3 << 6 is 0x30c0, its low byte 0xc0, or 0x29.
    #[test]
    fn utf8_pairs_become_latin1() {
        assert_eq!(latin1_from_utf8("Sauvegarde rapide Mod\u{e8}le \u{fc}".as_bytes()), b"Sauvegarde rapide Mod\xe8le \xfc");
        assert_eq!(latin1_from_utf8(b"plain"), b"plain");
        // A lead byte at the end takes the terminator: 0xc3 << 6 | 0 is 0xc0.
        assert_eq!(latin1_from_utf8(b"a\xc3"), b"a\xc0");
        // The quote of the install's text, U+2019: three bytes 0xe2 0x80 0x99: the pair 0xe2 0x80 gives 0x80, the 0x99 is copied.
        assert_eq!(latin1_from_utf8("\u{2019}".as_bytes()), [0x80, 0x99]);
    }

    /// : BOM bytes skipped one by one, a literal \n made a line feed, CR LF cut.
    #[test]
    fn the_reader_cleans_each_line() {
        let data = b"\xef\xbb\xbfHelp\r\nA\\nB\\n\r\nlast";
        let e = read_entries(data, true);
        assert_eq!(e, vec![b"Help".to_vec(), b"A\nB".to_vec(), b"last".to_vec()]);
        // Each BOM byte on its own, on any line.
        assert_eq!(read_entries(b"\xbbx\n\xbfy\n", true), vec![b"x".to_vec(), b"y".to_vec()]);
        // Without the flag the line keeps its line end.
        assert_eq!(read_entries(b"a\r\nb", false), vec![b"a\r\n".to_vec(), b"b".to_vec()]);
        assert!(read_entries(b"", true).is_empty());
    }

    /// : fgets(buffer, 0x200): a line of 600 bytes is two entries, 511 and 89.
    #[test]
    fn a_long_line_is_cut_at_511_bytes() {
        let mut data = vec![b'x'; 600];
        data.push(b'\n');
        let e = read_entries(&data, true);
        assert_eq!(e.len(), 2);
        assert_eq!((e[0].len(), e[1].len()), (511, 89));
    }

    #[test]
    fn language_names_choose_the_index_and_the_suffix() {
        assert_eq!(language_index("english"), 0);
        assert_eq!(language_index("french"), 1);
        assert_eq!(language_index("italian"), 2);
        assert_eq!(language_index("german"), 3);
        assert_eq!(language_index("spanish"), 4);
        assert_eq!(language_index("latam spanish"), 4);
        assert_eq!(language_index(""), 0);
        let suffixes: Vec<_> = (0..5).map(texture_suffix).collect();
        assert_eq!(suffixes, ["eng", "fre", "ita", "ger", "spa"]);
    }

    /// : language * stride + index, "" past the end.
    #[test]
    fn the_lookup_adds_the_language_block() {
        let lines: Vec<String> = (0..40).map(|i| format!("line{i}\r\n")).collect();
        let s = Strings::load(Some(lines.concat().as_bytes()), GAMEPAD_STRIDE);
        assert_eq!(s.text("english", 0), b"line0");
        assert_eq!(s.text("english", 7), b"line7");
        assert_eq!(s.text("french", 1), b"line9");
        assert_eq!(s.text("spanish", 7), b"line39");
        assert_eq!(s.text("spanish", 8), b"");
        assert_eq!(s.text("english", u32::MAX), b"");
        assert_eq!(Strings::load(None, 8).text("english", 0), b"");
    }

    /// The install's two files, as the game ships them: forty and fifty-five entries (`custom.txt`
    /// ends without a line end), the Italian block's "Salvataggio rapido" at 4.
    #[test]
    fn the_installs_files_read_as_the_languages_they_hold() {
        let Some(install) = crate::steam_install() else { return };
        let (Ok(pad), Ok(custom)) = (std::fs::read(install.join("override/gamepad.txt")), std::fs::read(install.join("override/custom.txt"))) else {
            return;
        };
        let pad = Strings::load(Some(&pad), GAMEPAD_STRIDE);
        let custom = Strings::load(Some(&custom), CUSTOM_STRIDE);
        assert_eq!(pad.entries.len(), 40);
        assert_eq!(custom.entries.len(), 55);
        assert_eq!(pad.text("english", 4), b"Quick Save");
        assert_eq!(pad.text("french", 1), b"Chef de groupe");
        assert_eq!(pad.text("italian", 4), b"Salvataggio rapido");
        // Latin-1: the French "Mode Discrétion" is 0xe9 in the byte string.
        assert_eq!(pad.text("french", 3), b"Mode Discr\xe9tion");
        assert_eq!(custom.text("english", 0), b"Force Speed Effects");
        assert_eq!(custom.text("english", 1).iter().filter(|&&b| b == b'\n').count(), 2, "the two \\n in the effects hint");
        assert_eq!(custom.text("german", 7), b"Leertaste");
    }

    #[test]
    fn the_glyph_goes_before_the_text() {
        assert_eq!(with_glyph("Menu", b'a'), "\u{10} Menu");
        assert_eq!(with_glyph("Menu", b'y'), "\u{13} Menu");
        assert_eq!(with_glyph("Menu", b'd'), "\u{14} Menu");
        assert_eq!(with_glyph("Menu", b'q'), "Menu");
        assert_eq!(button_icon(0x78, false), Some("cus_button_x"));
        assert_eq!(button_icon(0x79, true), Some("cus_button_yps"));
        assert_eq!(button_icon(0x64, false), None);
    }
}
