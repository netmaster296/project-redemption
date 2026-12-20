//! The framework's own disabled colour is tsl-gui's
//! `DISABLED_COLOR`, outside this table.

/// One static initializer: its address, the global it fills and the three floats it stores.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Init {
    pub init: u32,
    pub global: u32,
    pub rgb: [f32; 3],
}

/// The colour a global holds once the start-up has run (None: not a global of this table).
pub fn by_global(global: u32) -> Option<[f32; 3]> {
    TABLE.iter().find(|c| c.global == global).map(|c| c.rgb)
}

pub const A7FCD4: [f32; 3] = [0.3, 1.0, 0.3];
pub const A7FCE0: [f32; 3] = [1.0, 0.1, 0.1];
pub const A7FCEC: [f32; 3] = [0.3, 1.0, 1.0];
pub const A7FCF8: [f32; 3] = [0.3, 1.0, 1.0];
pub const A7FD04: [f32; 3] = [0.4, 0.4, 1.0];
pub const BLACK: [f32; 3] = [0.0, 0.0, 0.0];
pub const MAGENTA: [f32; 3] = [0.95, 0.0, 0.85];
/// : 0.4, 0.4, 0.3, the GUI grey (disabled buttons, locked rows, a
/// greyed check box's text, the map hider's locked note).
pub const GREY: [f32; 3] = [0.4, 0.4, 0.3];
pub const GOLD: [f32; 3] = [0.8, 0.65, 0.2];
/// : 0, 0.66, 0.98, the light blue (a category button not chosen, a
/// key row, an upgrade entry's text).
pub const BLUE: [f32; 3] = [0.0, 0.66, 0.98];
pub const GREY_35: [f32; 3] = [0.35, 0.35, 0.35];
pub const A7FD7C: [f32; 3] = [0.0, 0.64, 0.96];
pub const BLUE_2: [f32; 3] = [0.0, 0.66, 0.98];
pub const GREY_2: [f32; 3] = [0.4, 0.4, 0.3];
pub const DULL_GOLD: [f32; 3] = [0.64, 0.53, 0.18];
/// : 0.7, 0.7, 0.6, the highlight (a hovered button's text, the
/// pulsing border, the chosen tab).
pub const HIGHLIGHT: [f32; 3] = [0.7, 0.7, 0.6];
pub const HEAL_GREEN: [f32; 3] = [0.28, 0.92, 0.11];
pub const NONE: [f32; 3] = [-1.0, -1.0, -1.0];
pub const RED: [f32; 3] = [0.74, 0.11, 0.0];
pub const BROWN: [f32; 3] = [0.31, 0.25, 0.09];
pub const DARK: [f32; 3] = [0.05, 0.35, 0.27];
pub const CYAN: [f32; 3] = [0.4, 1.0, 1.0];
pub const A7FE00: [f32; 3] = [1.0, 1.0, 1.0];
pub const YELLOW: [f32; 3] = [0.98, 1.0, 0.0];
pub const WHITE: [f32; 3] = [1.0, 1.0, 1.0];
pub const NORMAL: [f32; 3] = [0.1, 0.7, 0.55];
pub const AMBER: [f32; 3] = [0.98, 0.45, 0.0];
pub const DARK_BLUE: [f32; 3] = [0.0, 0.33, 0.5];
pub const ORANGE: [f32; 3] = [0.95, 0.66, 0.3];

/// Every initializer of, in the game's order ( between them builds
/// a CExoString, not a colour).
pub const TABLE: [Init; 29] = [
    Init { init: 0x984530, global: 0xa7fce0, rgb: A7FCE0 },
    Init { init: 0x984560, global: 0xa7fcd4, rgb: A7FCD4 },
    Init { init: 0x984590, global: 0xa7fd04, rgb: A7FD04 },
    Init { init: 0x9845c0, global: 0xa7fcf8, rgb: A7FCF8 },
    Init { init: 0x9845f0, global: 0xa7fcec, rgb: A7FCEC },
    Init { init: 0x984640, global: 0xa7fe00, rgb: A7FE00 },
    Init { init: 0x984660, global: 0xa7fd70, rgb: GREY_35 },
    Init { init: 0x984690, global: 0xa7fd7c, rgb: A7FD7C },
    Init { init: 0x9846c0, global: 0xa7fdc4, rgb: NONE },
    Init { init: 0x9846f0, global: 0xa7fd34, rgb: BLACK },
    Init { init: 0x984710, global: 0xa7fe18, rgb: WHITE },
    Init { init: 0x984730, global: 0xa7fd88, rgb: BLUE_2 },
    Init { init: 0x984760, global: 0xa7fe0c, rgb: YELLOW },
    Init { init: 0x984790, global: 0xa7fdf4, rgb: CYAN },
    Init { init: 0x9847c0, global: 0xa7fdd0, rgb: RED },
    Init { init: 0x9847f0, global: 0xa7fdb8, rgb: HEAL_GREEN },
    Init { init: 0x984820, global: 0xa7fe30, rgb: AMBER },
    Init { init: 0x984850, global: 0xa7fd40, rgb: MAGENTA },
    Init { init: 0x984880, global: 0xa7fd4c, rgb: GREY },
    Init { init: 0x9848b0, global: 0xa7fde8, rgb: DARK },
    Init { init: 0x9848e0, global: 0xa7fdac, rgb: HIGHLIGHT },
    Init { init: 0x984910, global: 0xa7fe24, rgb: NORMAL },
    Init { init: 0x984940, global: 0xa7fe48, rgb: ORANGE },
    Init { init: 0x984970, global: 0xa7fda0, rgb: DULL_GOLD },
    Init { init: 0x9849a0, global: 0xa7fddc, rgb: BROWN },
    Init { init: 0x9849d0, global: 0xa7fd94, rgb: GREY_2 },
    Init { init: 0x984a00, global: 0xa7fd58, rgb: GOLD },
    Init { init: 0x984a30, global: 0xa7fd64, rgb: BLUE },
    Init { init: 0x984a60, global: 0xa7fe3c, rgb: DARK_BLUE },
];

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn the_named_colours_have_expected_bits() {
        let bits = |c: [f32; 3]| c.map(f32::to_bits);
        assert_eq!(bits(HIGHLIGHT), [0x3f33_3333, 0x3f33_3333, 0x3f19_999a]);
        assert_eq!(bits(GREY), [0x3ecc_cccd, 0x3ecc_cccd, 0x3e99_999a]);
        assert_eq!(bits(NORMAL), [0x3dcc_cccd, 0x3f33_3333, 0x3f0c_cccd]);
        assert_eq!(bits(DARK), [0x3d4c_cccd, 0x3eb3_3333, 0x3e8a_3d71]);
        assert_eq!(bits(ORANGE), [0x3f73_3333, 0x3f28_f5c3, 0x3e99_999a]);
        assert_eq!(bits(BLUE), [0, 0x3f28_f5c3, 0x3f7a_e148]);
        assert_eq!(bits(RED), [0x3f3d_70a4, 0x3de1_47ae, 0]);
        assert_eq!(bits(DARK_BLUE), [0, 0x3ea8_f5c3, 0x3f00_0000]);
        assert_eq!(bits(WHITE), [0x3f80_0000; 3]);
        assert_eq!(by_global(0xa7fdac), Some(HIGHLIGHT));
        assert_eq!(by_global(0xa7fe24), Some(NORMAL));
        assert_eq!(by_global(0xa7fd10), None);
        // Each global once, three floats apart from any other.
        let mut globals: Vec<u32> = TABLE.iter().map(|c| c.global).collect();
        globals.sort();
        assert!(globals.windows(2).all(|w| w[1] - w[0] >= 12));
    }
}
