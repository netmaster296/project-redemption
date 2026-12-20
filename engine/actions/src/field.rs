//! The game's object fields the standalone functions read and write, by where they are (the
//! creature, its pathing record, its stats, its area, a placeable), their offset and their
//! width. legacy-hook reads and writes them in the game's memory; tsl-sim maps the ones it
//! models onto its own state and keeps the rest beside the creature's combat round.

/// Where a field is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Base {
    /// The object itself (a CSWSCreature).
    Creature,
    /// The creature's pathing record.
    Pathing,
    /// The creature's stats.
    Stats,
    /// The creature's area (CSWSObject::GetArea's CSWSArea).
    Area,
    /// A placeable, by its id.
    Placeable(u32),
}

/// A field: where, the offset and the width in bytes (1, 2 or 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Field {
    pub base: Base,
    pub offset: u16,
    pub width: u8,
}

impl Field {
    pub const fn creature(offset: u16) -> Field {
        Field { base: Base::Creature, offset, width: 4 }
    }

    pub const fn creature_byte(offset: u16) -> Field {
        Field { base: Base::Creature, offset, width: 1 }
    }

    pub const fn pathing(offset: u16) -> Field {
        Field { base: Base::Pathing, offset, width: 4 }
    }

    pub const fn stats(offset: u16) -> Field {
        Field { base: Base::Stats, offset, width: 4 }
    }

    pub const fn area(offset: u16) -> Field {
        Field { base: Base::Area, offset, width: 4 }
    }

    pub const fn placeable(id: u32, offset: u16) -> Field {
        Field { base: Base::Placeable(id), offset, width: 4 }
    }

    /// The same field `n` dwords further on (an array's element).
    pub const fn at(self, n: u16) -> Field {
        Field { offset: self.offset + 4 * n, ..self }
    }

    /// `value` cut to the field's width.
    pub fn fit(self, value: u32) -> u32 {
        match self.width {
            1 => value & 0xff,
            2 => value & 0xffff,
            _ => value,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_fit_their_width_and_index_arrays() {
        assert_eq!(Field::creature_byte(0x110c).fit(0x1ff), 0xff);
        assert_eq!(Field::creature(0x10bc).at(7).offset, 0x10d8);
        assert_eq!(Field::placeable(9, 0xdc).base, Base::Placeable(9));
    }
}
