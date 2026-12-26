//! - `ps`: the product name, lower
//! cased, contains "ps3", "ps4" or "playstation"; or the product GUID is the DualShock 4's
//! - `ds4`: the product GUID is 0x05c4054c-0000-0000-0000-
//! 504944564944, a vendor and product id GUID (DIDEVTYPE vendor 0x054c, product 0x05c4) with the
//! bytes "PIDVID" at its end.
//!
//! Both flags are cleared at the start of each call, so after the constructor's loop they describe the
//! last pad it ran for. A pad whose GetDeviceInfo failed leaves
//! them cleared. the engine also prints the name (`__wprintf("%s\n")`): a debug line, left out.

/// The wrapper's two flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ControllerFlags {
    pub ds4: bool,
    pub ps: bool,
}

/// The DualShock 4's guidProduct as builds it on the stack and compares (memcmp of 16).
pub const DS4_GUID: [u8; 16] = [0x4c, 0x05, 0xc4, 0x05, 0, 0, 0, 0, 0, 0, b'P', b'I', b'D', b'V', b'I', b'D'];

/// The names the product name is searched for, after the lower casing.
pub const PLAYSTATION_NAMES: [&str; 3] = ["ps3", "ps4", "playstation"];

const EXTRA_PLAYSTATION_NAMES: [&str; 3] = ["ps5", "dualsense", "dualshock"];

const SONY_VID: u16 = 0x054c;
const SONY_PLAYSTATION_PIDS: [u16; 5] = [
    0x05c4, // DualShock 4 v1
    0x09cc, // DualShock 4 v2
    0x0ba0, // DualShock 4 USB wireless adaptor
    0x0ce6, // DualSense (PS5)
    0x0df2, // DualSense Edge
];

/// for a pad whose DIDEVICEINSTANCE was read: the flags it sets. The 260-byte name is
/// lower cased byte by byte (`_tolower`, the C locale: only A-Z change) with its last byte forced to 0
/// and searched as a C string.
pub fn detect(product_name: &[u8], product_guid: &[u8; 16]) -> ControllerFlags {
    let mut name: Vec<u8> = product_name.iter().copied().take(260).collect();
    name.resize(260, 0);
    name[259] = 0;
    for byte in &mut name {
        *byte = byte.to_ascii_lowercase();
    }
    let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
    let name = &name[..end];
    let mut flags = ControllerFlags::default();
    if PLAYSTATION_NAMES
        .iter()
        .chain(EXTRA_PLAYSTATION_NAMES.iter())
        .any(|needle| contains(name, needle.as_bytes()))
    {
        flags.ps = true;
    }
    if &product_guid[10..16] == b"PIDVID" {
        let vid = u16::from_le_bytes([product_guid[0], product_guid[1]]);
        let pid = u16::from_le_bytes([product_guid[2], product_guid[3]]);
        if vid == SONY_VID && SONY_PLAYSTATION_PIDS.contains(&pid) {
            flags.ps = true;
        }
    }
    if *product_guid == DS4_GUID {
        flags.ps = true;
        flags.ds4 = true;
    }
    flags
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// The flags after the constructor's loop over its pads: each call starts from cleared flags, so the
/// last pad's alone remain. `None` stands for a pad whose GetDeviceInfo failed.
pub fn flags_after_loop(pads: &[Option<ControllerFlags>]) -> ControllerFlags {
    pads.last().copied().flatten().unwrap_or_default()
}
