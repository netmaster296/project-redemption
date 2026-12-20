use super::globals::Kind;

pub const BOOLEANS: i32 = 160;
pub const NUMBERS: i32 = 32;
/// Where the numbers start.
pub const NUMBERS_AT: usize = 0x14;
/// The variables' bytes.
pub const SIZE: usize = NUMBERS_AT + NUMBERS as usize;

pub type Image = [u8; SIZE];

/// One local variable. Out-of-range indices read 0. A boolean is its bit as it sits in its
/// word, not 0/1: local boolean 5 reads as 32, and 31 as INT_MIN.
pub fn value(image: &Image, index: i32, kind: Kind) -> i32 {
    match kind {
        Kind::Boolean if (0..BOOLEANS).contains(&index) => {
            let at = (index / 32) as usize * 4;
            let word = u32::from_le_bytes(image[at..at + 4].try_into().unwrap());
            (word & (1 << (index % 32))) as i32
        }
        Kind::Number if (0..NUMBERS).contains(&index) => image[NUMBERS_AT + index as usize] as i32,
        _ => 0,
    }
}

/// The write a SetLocalBoolean / SetLocalNumber makes, as (offset in the variables, bytes): a
/// boolean sets or clears its bit (its word rewritten); a number outside -128..=127 is ignored,
/// otherwise stored as a byte (so -1 reads back as 255). Out-of-range indices change nothing.
pub fn write(image: &Image, index: i32, new: i32, kind: Kind) -> Option<(usize, Vec<u8>)> {
    match kind {
        Kind::Boolean if (0..BOOLEANS).contains(&index) => {
            let at = (index / 32) as usize * 4;
            let word = u32::from_le_bytes(image[at..at + 4].try_into().unwrap());
            let bit = 1u32 << (index % 32);
            let word = if new != 0 { word | bit } else { word & !bit };
            Some((at, word.to_le_bytes().to_vec()))
        }
        Kind::Number if (0..NUMBERS).contains(&index) && (-128..=127).contains(&new) => Some((NUMBERS_AT + index as usize, vec![new as u8])),
        _ => None,
    }
}

/// Applies a setter to the variables; whether anything changed hands.
pub fn set(image: &mut Image, index: i32, new: i32, kind: Kind) -> bool {
    match write(image, index, new, kind) {
        Some((at, bytes)) => {
            image[at..at + bytes.len()].copy_from_slice(&bytes);
            true
        }
        None => false,
    }
}

/// The variables a saved object's SWVarTable holds (CSWVarTable::LoadVarTable): BitArray's
/// five words, ByteArray's 32 bytes; missing entries stay 0.
pub fn from_arrays(bits: &[u32], bytes: &[u8]) -> Image {
    let mut image = [0u8; SIZE];
    for (i, word) in bits.iter().take(5).enumerate() {
        image[4 * i..4 * i + 4].copy_from_slice(&word.to_le_bytes());
    }
    for (i, &b) in bytes.iter().take(NUMBERS as usize).enumerate() {
        image[NUMBERS_AT + i] = b;
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn booleans_are_raw_bits() {
        let mut image = [0u8; SIZE];
        image[0] = 1 << 5;
        image[3] = 0x80; // boolean 31
        image[4] = 1; // boolean 32
        image[NUMBERS_AT + 2] = 200;
        assert_eq!(value(&image, 5, Kind::Boolean), 32);
        assert_eq!(value(&image, 31, Kind::Boolean), i32::MIN);
        assert_eq!(value(&image, 32, Kind::Boolean), 1);
        assert_eq!(value(&image, 160, Kind::Boolean), 0);
        assert_eq!(value(&image, -1, Kind::Boolean), 0);
        assert_eq!(value(&image, 2, Kind::Number), 200);
        assert_eq!(value(&image, 32, Kind::Number), 0);
    }

    #[test]
    fn writes_set_bits_and_signed_bytes() {
        let mut image = [0u8; SIZE];
        image[0] = 0b0010_0000;
        assert_eq!(write(&image, 5, 0, Kind::Boolean), Some((0, vec![0, 0, 0, 0])));
        assert_eq!(write(&image, 33, 1, Kind::Boolean), Some((4, 2u32.to_le_bytes().to_vec())));
        assert_eq!(write(&image, 160, 1, Kind::Boolean), None);
        assert_eq!(write(&image, 3, -1, Kind::Number), Some((NUMBERS_AT + 3, vec![255])));
        assert_eq!(write(&image, 3, 128, Kind::Number), None);
        assert_eq!(write(&image, 32, 1, Kind::Number), None);
        assert!(set(&mut image, 3, -1, Kind::Number));
        assert_eq!(value(&image, 3, Kind::Number), 255);
    }
}
