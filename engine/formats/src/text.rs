//! Game text is Windows-1252 in the English release (other languages use other code pages).

/// Windows-1252 code points for bytes 0x80..=0x9F; the rest of the page matches Latin-1.
const HIGH: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

pub fn decode(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9f => HIGH[(b - 0x80) as usize],
            _ => b as char,
        })
        .collect()
}

/// The inverse of `decode`; characters Windows-1252 can't represent become '?'.
pub fn encode(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| match c as u32 {
            0..=0x7f | 0xa0..=0xff => c as u8,
            _ => HIGH.iter().position(|&h| h == c).map_or(b'?', |i| 0x80 + i as u8),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn encode_inverts_decode_for_every_byte() {
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(super::encode(&super::decode(&all)), all);
        assert_eq!(super::encode("日"), b"?");
    }

    #[test]
    fn decodes_windows_1252() {
        assert_eq!(super::decode(b"Revan\x92s \x93fall\x94 \xe9"), "Revan’s “fall” é");
    }
}
