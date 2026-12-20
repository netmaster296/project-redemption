//! The movie settings of swkotor2.ini and the options' [Movies Shown] bits.

use std::path::Path;

pub const SHOWN_BYTES: usize = 11;

#[derive(Clone, Debug, PartialEq)]
pub struct MovieOptions {
    /// [Game Options] Disable Movies.
    pub disable_movies: bool,
    /// [Display Options] Disable Intro Movies: in the user's ini, ignored by the engine.
    pub disable_intro_key: bool,
    /// [Sound Options] Movie Volume.
    pub volume: f32,
    pub shown: [u8; SHOWN_BYTES],
}

impl Default for MovieOptions {
    fn default() -> MovieOptions {
        MovieOptions { disable_movies: false, disable_intro_key: false, volume: 100.0, shown: [0; SHOWN_BYTES] }
    }
}

/// The value of `key` under `[section]` in ini text (names compared without case).
pub fn value<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let mut current = "";
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = name;
        } else if current.eq_ignore_ascii_case(section)
            && let Some((k, v)) = line.split_once('=')
            && k.trim().eq_ignore_ascii_case(key)
        {
            return Some(v.trim());
        }
    }
    None
}

/// CExoString::AsINT: atoi.
pub fn atoi(text: &str) -> i32 {
    let t = text.trim_start();
    let (sign, digits) = match t.strip_prefix('-') {
        Some(r) => (-1, r),
        None => (1, t.strip_prefix('+').unwrap_or(t)),
    };
    let n: String = digits.chars().take_while(char::is_ascii_digit).collect();
    sign * n.parse::<i64>().unwrap_or(0).min(i32::MAX as i64) as i32
}

impl MovieOptions {
    pub fn from_text(text: &str) -> MovieOptions {
        let mut o = MovieOptions::default();
        o.disable_movies = value(text, "Game Options", "Disable Movies").is_some_and(|v| atoi(v) != 0);
        o.disable_intro_key = value(text, "Display Options", "Disable Intro Movies").is_some_and(|v| atoi(v) != 0);
        if let Some(v) = value(text, "Sound Options", "Movie Volume") {
            o.volume = atoi(v).clamp(0, 100) as f32;
        }
        for (i, b) in o.shown.iter_mut().enumerate() {
            // Missing keys read as 0.
            *b = value(text, "Movies Shown", &format!("Movie{i:2}")).map_or(0, atoi) as u8;
        }
        o
    }

    /// The install's swkotor2.ini, read only.
    pub fn load(game: &Path) -> MovieOptions {
        std::fs::read_to_string(game.join("swkotor2.ini")).map(|t| MovieOptions::from_text(&t)).unwrap_or_default()
    }

    /// GetMovieShown for movies.2da row `row`.
    pub fn is_shown(&self, row: usize) -> bool {
        self.shown.get(row >> 3).is_some_and(|b| b & (1 << (row & 7)) != 0)
    }

    /// SetMovieShown(row, 1): the bit set; false for a row beyond the eleven bytes (88 rows).
    pub fn set_shown(&mut self, row: usize) -> bool {
        match self.shown.get_mut(row >> 3) {
            Some(b) => {
                *b |= 1 << (row & 7);
                true
            }
            None => false,
        }
    }

    /// `text` with the [Movies Shown] keys rewritten from `self` (the other lines as they are)
    /// the section is appended when the text has none. the game's save writes the whole options
    /// file; this writes the one section, and only to a copy of the ini.
    pub fn with_shown_written(&self, text: &str) -> String {
        let mut out = String::new();
        let mut in_section = false;
        let mut written = false;
        let mut lines = text.lines().peekable();
        let emit = |out: &mut String| {
            // the game's order: Movie10 down to Movie 0.
            for i in (0..SHOWN_BYTES).rev() {
                out.push_str(&format!("Movie{i:2}={}\n", self.shown[i]));
            }
        };
        while let Some(line) = lines.next() {
            let t = line.trim();
            if let Some(name) = t.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                if in_section {
                    in_section = false;
                }
                out.push_str(line);
                out.push('\n');
                if name.eq_ignore_ascii_case("Movies Shown") {
                    in_section = true;
                    written = true;
                    emit(&mut out);
                }
                continue;
            }
            if !in_section {
                out.push_str(line);
                out.push('\n');
            }
        }
        if !written {
            out.push_str("[Movies Shown]\n");
            emit(&mut out);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INI: &str = "[Display Options]\nDisable Movies=1\nDisable Intro Movies=1\n[Game Options]\nX=1\n[Sound Options]\nMovie Volume=85\n[Movies Shown]\nMovie10=1\nMovie 9=1\nMovie 0=13\nMovie 3=129\n[Other]\nA=b\n";

    #[test]
    fn the_game_reads_disable_movies_from_game_options() {
        let o = MovieOptions::from_text(INI);
        // The key under [Display Options] is not the game's.
        assert!(!o.disable_movies);
        assert!(o.disable_intro_key);
        assert_eq!(o.volume, 85.0);
        let g = MovieOptions::from_text("[Game Options]\nDisable Movies=1\n");
        assert!(g.disable_movies);
    }

    #[test]
    fn shown_bits_follow_movies_2da_rows() {
        let mut o = MovieOptions::from_text(INI);
        assert_eq!(o.shown[0], 13);
        assert_eq!(o.shown[3], 129);
        assert_eq!(o.shown[10], 1);
        // Row 0 (trailer), 2 and 3 are in byte 0's 13 = 0b1101.
        assert!(o.is_shown(0) && !o.is_shown(1) && o.is_shown(2) && o.is_shown(3));
        // Row 24 is bit 0 of byte 3; 31 its top bit.
        assert!(o.is_shown(24) && o.is_shown(31) && !o.is_shown(25));
        assert!(o.set_shown(1) && o.is_shown(1));
        assert!(!o.set_shown(88));
    }

    #[test]
    fn writing_replaces_only_the_section() {
        let mut o = MovieOptions::from_text(INI);
        o.set_shown(1);
        let text = o.with_shown_written(INI);
        assert!(text.contains("Movie 0=15\n") && text.contains("Movie10=1\n") && text.contains("[Other]\nA=b\n"));
        assert_eq!(MovieOptions::from_text(&text), o);
        // A text without the section gets one.
        let fresh = o.with_shown_written("[Game Options]\nX=1\n");
        assert_eq!(MovieOptions::from_text(&fresh).shown, o.shown);
    }
}
