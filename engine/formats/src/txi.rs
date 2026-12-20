//! TXI texture options: "key value" lines stored after a TPC's pixels or as a separate.txi
//! resource next to a TGA. Keys are matched case-insensitively, as the engine's parsers
//! (__stricmp on the first word) do.
//!
//! Three parsers in the engine read the same text, each picking out its own keys:
//! - CAurTextureBasic::ParseField: proceduretype (dirty, dirty2, dirty3, water
//! life, perlin, arturo, wave, cycle, random, ringtexdistort), filerange, defaultwidth
//! defaultheight, downsamplemax, downsamplemin, mipmap, filter, maptexelstopixels, gamma
//! isbumpmap, clamp, alphamean, isdiffusebumpmap, isspecularbumpmap, bumpmapscaling
//! specularcolor, numx, numy, cube, bumpintensity, temporary, useglobalalpha
//! isenvironmentmapped, envmapalpha, diffusebumpintensity, specularbumpintensity
//! - Material::ParseField: bumpmaptexture, bumpyshinytexture, envmaptexture
//! blending (additive or punchthrough), decal, renderbmlmtype, wateralpha
//! - the texture controllers: speed, channelscale[0-3], channeltranslate[0-3], distort
//! distortangle, distortionamplitude (TextureController), fps (CycleTIDTextureController)
//! waterwidth, waterheight, anglecyclespeed, forcecyclespeed (WaterTextureController)
//! arturowidth, arturoheight (ArturoTextureController).

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Txi {
    /// Every line's key (lowercase) and the rest of the line, in file order. A later line
    /// repeats a key the way the engine's parsers see it: the last one wins.
    pub fields: Vec<(String, String)>,
    /// Lists: key (lowercase) -> rows of whitespace-separated numbers.
    pub lists: Vec<(String, Vec<Vec<f32>>)>,
}

/// Keys whose value is a row count followed by that many rows: the font metrics (CAurFontInfo)
/// and the texture controllers' channel lists ("%d" a count, then that many
/// lines; no count, lines up to one starting "endlist").
const LIST_KEYS: [&str; 4] = ["upperleftcoords", "lowerrightcoords", "channelscale", "channeltranslate"];

/// One TXI line as the engine's parsers see it, in file order.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// The key (lowercase) and the rest of the line.
    Field(String, String),
    /// A list key (lowercase) and its rows.
    List(String, Vec<Vec<f32>>),
}

/// The lines of a TXI text in order (blank lines dropped; a list key takes its rows with it).
pub fn lines(text: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let mut lines = text.lines().map(|l| l.trim_matches(|c: char| c.is_whitespace() || c == '\0'));
    while let Some(line) = lines.next() {
        if line.is_empty() {
            continue;
        }
        let (key, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let key = key.to_ascii_lowercase();
        let rest = rest.trim();
        if LIST_KEYS.contains(&key.as_str()) {
            let row = |row: &str| -> Vec<f32> { row.split_whitespace().filter_map(|v| v.parse().ok()).collect() };
            let rows = match rest.split_whitespace().next().and_then(|n| n.parse::<i64>().ok()) {
                Some(count) => lines.by_ref().take(count.max(0) as usize).map(row).collect(),
                None => lines.by_ref().take_while(|l| !l.starts_with("endlist")).map(row).collect(),
            };
            out.push(Line::List(key, rows));
        } else {
            out.push(Line::Field(key, rest.to_string()));
        }
    }
    out
}

impl Txi {
    pub fn parse(text: &str) -> Txi {
        let mut txi = Txi::default();
        for line in lines(text) {
            match line {
                Line::Field(k, v) => txi.fields.push((k, v)),
                Line::List(k, rows) => txi.lists.push((k, rows)),
            }
        }
        txi
    }

    /// The value of the last line with this key.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.fields.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.as_str())
    }

    /// The first number of the key's value.
    pub fn number(&self, key: &str) -> Option<f32> {
        self.get(key)?.split_whitespace().next()?.parse().ok()
    }

    /// The key's value as numbers (e.g. "specularcolor 1 1 1").
    pub fn numbers(&self, key: &str) -> Vec<f32> {
        self.get(key).map(|v| v.split_whitespace().filter_map(|n| n.parse().ok()).collect()).unwrap_or_default()
    }

    /// A boolean the way Parse_bool reads it: a number (non-zero is true) or true/false.
    pub fn flag(&self, key: &str) -> Option<bool> {
        let v = self.get(key)?.split_whitespace().next()?;
        if v.eq_ignore_ascii_case("true") {
            Some(true)
        } else if v.eq_ignore_ascii_case("false") {
            Some(false)
        } else {
            v.parse::<f32>().ok().map(|n| n != 0.0)
        }
    }

    /// A texture name value; "NULL" and empty mean none.
    pub fn texture(&self, key: &str) -> Option<&str> {
        let v = self.get(key)?.split_whitespace().next()?;
        (!v.eq_ignore_ascii_case("null")).then_some(v)
    }

    pub fn list(&self, key: &str) -> Option<&[Vec<f32>]> {
        self.lists.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, rows)| rows.as_slice())
    }

    /// Merges `other` after this one (its lines win), as a separate .txi read after a
    /// texture's own would.
    pub fn extend(&mut self, other: Txi) {
        self.fields.extend(other.fields);
        self.lists.extend(other.lists);
    }

    /// Material::ParseField's blending modes.
    pub fn blending(&self) -> Blending {
        match self.get("blending").map(|b| b.split_whitespace().next().unwrap_or("").to_string()) {
            // The engine compares with strcmp: case matters.
            Some(b) if b == "additive" => Blending::Additive,
            Some(b) if b == "punchthrough" => Blending::PunchThrough,
            _ => Blending::Normal,
        }
    }
}

/// How a material blends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Blending {
    /// glBlendFunc(SRC_ALPHA, ONE_MINUS_SRC_ALPHA), depth writes on.
    #[default]
    Normal,
    /// glBlendFunc(SRC_ALPHA, ONE), depth writes off.
    Additive,
    /// glBlendFunc(ONE, ZERO) with the alpha test (GL_GREATER) on.
    PunchThrough,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_and_lists() {
        let txi = Txi::parse(
            "EnvMapTexture CM_Baremetal\r\nblending additive\r\n\r\nnumx 2\r\nnumx 4\r\ndecal 1\r\nupperleftcoords 2\r\n0.0 1.0 0\r\n0.5 1.0 0\r\nspecularcolor 1 0.5 0.25\r\nbumpmaptexture NULL\r\n",
        );
        assert_eq!(txi.texture("envmaptexture"), Some("CM_Baremetal"));
        assert_eq!(txi.blending(), Blending::Additive);
        assert_eq!(txi.number("NUMX"), Some(4.0));
        assert_eq!(txi.flag("decal"), Some(true));
        assert_eq!(txi.list("upperleftcoords").unwrap(), &[vec![0.0, 1.0, 0.0], vec![0.5, 1.0, 0.0]]);
        assert_eq!(txi.numbers("specularcolor"), [1.0, 0.5, 0.25]);
        assert_eq!(txi.texture("bumpmaptexture"), None);
        assert_eq!(Txi::parse("blending Additive").blending(), Blending::Normal);
        assert_eq!(Txi::parse("blending punchthrough\n").blending(), Blending::PunchThrough);
    }

    /// lists: a count and that many lines (plc_water01b's), or lines up to
    /// "endlist"; the rows are not keys of their own.
    #[test]
    fn channel_lists() {
        let txi = Txi::parse("proceduretype water\nchannelscale 4\n0.2\n0.2\n0.2\n30.2\nchanneltranslate\n0.5\n0.7\nendlist\ndistort 2\n");
        assert_eq!(txi.list("channelscale").unwrap(), &[vec![0.2], vec![0.2], vec![0.2], vec![30.2]]);
        assert_eq!(txi.list("channeltranslate").unwrap(), &[vec![0.5], vec![0.7]]);
        assert_eq!(txi.number("distort"), Some(2.0));
        assert!(txi.get("0.2").is_none() && txi.get("endlist").is_none());
        assert_eq!(lines("a 1\nchannelscale 1\n3\n").len(), 2);
    }
}
