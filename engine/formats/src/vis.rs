//! VIS room visibility: for each room of an area, the rooms that may be seen from it. The
//! renderer uses it to cull rooms; nothing in the walkmesh queries depends on it.
//!
//! Each room's entry is a line "room count" followed by `count` lines each naming one room

use crate::{ResRef, Result, bad, text};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Visibility {
    /// (room, the rooms visible from it), in file order.
    pub rooms: Vec<(ResRef, Vec<ResRef>)>,
}

impl Visibility {
    pub fn parse(data: &[u8]) -> Result<Visibility> {
        let source = text::decode(data);
        let mut lines = source.lines().filter(|l| !l.trim().is_empty());
        let mut rooms = Vec::new();
        while let Some(line) = lines.next() {
            let mut fields = line.split_whitespace();
            let room = ResRef::new(fields.next().unwrap_or_default());
            // A missing or unreadable count leaves the engine's 0.
            let count: usize = fields.next().and_then(|c| c.parse().ok()).unwrap_or(0);
            let visible = (0..count)
                .map(|_| {
                    let line = lines.next().ok_or_else(|| bad(format!("VIS: ends inside the list for {room}")))?;
                    Ok(ResRef::new(line.split_whitespace().next().unwrap_or_default()))
                })
                .collect::<Result<_>>()?;
            rooms.push((room, visible));
        }
        Ok(Visibility { rooms })
    }

    /// The rooms visible from `room`, or None if the file has no entry for it.
    pub fn visible_from(&self, room: &str) -> Option<&[ResRef]> {
        self.rooms.iter().find(|(r, _)| r.as_str().eq_ignore_ascii_case(room)).map(|(_, v)| v.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use super::Visibility;

    #[test]
    fn sample() {
        let vis = Visibility::parse(b"001ebo2 2\r\n  001ebo5\r\n  001EBO7\r\n001ebo5 0\r\n").unwrap();
        assert_eq!(vis.rooms.len(), 2);
        let seen: Vec<&str> = vis.visible_from("001EBO2").unwrap().iter().map(|r| r.as_str()).collect();
        assert_eq!(seen, ["001ebo5", "001ebo7"]);
        assert_eq!(vis.visible_from("001ebo5"), Some(&[][..]));
        assert!(Visibility::parse(b"a 3\n b\n").is_err());
    }
}
