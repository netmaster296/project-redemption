//! The client's movie player as the scripts reach it.
//!
//! The simulation has no screen: a script's movie becomes a [`Request`] the viewer plays and
//! reports back with [`Movies::finish`]. The world clock is not stopped for PlayMovie and
//! PlayMovieQueue (nothing in the handlers pauses it), so `finish` advances it by the time the
//! movies took; the load movies paused it, so there it stands still.

use std::path::Path;

use crate::clock::WorldTimer;

/// Which handler asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// PlayMovie.
    PlayMovie,
    /// PlayMovieQueue.
    Queue,
    /// PlayLoadModuleMovies (StartNewModule's movies).
    ModuleLoad,
}

/// Movies to play, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub source: Source,
    /// The names as the list holds them.
    pub movies: Vec<String>,
    /// Per movie: may the player skip it (Esc, the left button).
    pub skippable: Vec<bool>,
    /// PlayMovieQueue's argument.
    pub allow_skips: bool,
    /// PlayMovie's second argument.
    pub streaming_music: bool,
    /// The routine that asked was PlayMovie with a music argument of 0: the sound engine's
    /// call before it (the music pauses for the movie). Informational.
    pub pauses_music: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Movies {
    /// "Disable Movies".
    pub disabled: bool,
    pub queue: Vec<String>,
    pub queue_flags: Vec<i32>,
    /// StartNewModule's list.
    pub load: Vec<String>,
    /// : module load movies have been started and not waited for.
    pub load_playing: bool,
    /// What the viewer is to play, oldest first.
    pub requests: Vec<Request>,
    /// The options' game-complete byte.
    pub game_complete: u8,
    /// Names AddMovieToExoArrayList marked seen (SetMovieShown), for the viewer's options.
    pub shown: Vec<String>,
    /// Achievement ids unlocked.
    pub achievements: Vec<u32>,
    /// Movies played to their end or skipped, as the viewer reported them.
    pub played: Vec<(String, bool)>,
}

/// : the movies that unlock a Steam achievement.
pub fn achievement(name: &str) -> Option<u32> {
    match name.to_ascii_lowercase().as_str() {
        "malmov12" => Some(8),
        "malmov14" => Some(9),
        "permov07" => Some(1),
        "permov06" => Some(2),
        _ => None,
    }
}

/// Whether the install's Movies folder holds NAME.bik (names compare without case).
pub fn movie_file_exists(game: &Path, name: &str) -> bool {
    let stem = name.strip_suffix(".bik").or_else(|| name.strip_suffix(".BIK")).unwrap_or(name);
    let want = format!("{stem}.bik").to_ascii_lowercase();
    let Ok(dir) = std::fs::read_dir(game) else { return false };
    let Some(movies) = dir.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("movies")) else { return false };
    std::fs::read_dir(movies.path()).into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().to_ascii_lowercase() == want)
}

impl Movies {
    /// AddMovieToExoArrayList: whether `list` took the name.
    fn add(game: &Path, list: &mut Vec<String>, shown: &mut Vec<String>, name: &str) -> bool {
        if name.is_empty() {
            return false;
        }
        if name.contains(':') {
            if !list.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                list.push(name.to_string());
            }
            return true;
        }
        if !movie_file_exists(game, name) {
            return false;
        }
        if !list.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            list.push(name.to_string());
        }
        shown.push(name.to_string());
        true
    }

    fn achieve(&mut self, name: &str) {
        if let Some(id) = achievement(name) {
            self.achievements.push(id);
        }
    }

    /// PlayMovie(name, music): the request, or nothing when movies are disabled or the movie
    /// isn't there.
    pub fn play_movie(&mut self, game: &Path, name: &str, streaming_music: bool) -> bool {
        self.achieve(name);
        if self.disabled {
            return false;
        }
        let mut list = Vec::new();
        if !Movies::add(game, &mut list, &mut self.shown, name) {
            return false;
        }
        self.requests.push(Request { source: Source::PlayMovie, skippable: vec![true; list.len()], movies: list, allow_skips: false, streaming_music, pauses_music: !streaming_music });
        self.cap();
        true
    }

    /// QueueMovie(name, skippable).
    pub fn queue_movie(&mut self, game: &Path, name: &str, skippable: bool) -> bool {
        self.achieve(name);
        if name.eq_ignore_ascii_case("malmov12") || name.eq_ignore_ascii_case("malmov14") {
            self.game_complete = self.game_complete.wrapping_add(1);
        }
        // AddMovieToMovieQueue: the flag first, whatever becomes of the name.
        self.queue_flags.push(skippable as i32);
        Movies::add(game, &mut self.queue, &mut self.shown, name)
    }

    /// PlayMovieQueue(allow_skips): plays the queue, then clears both lists
    /// (the game empties them even when nothing played).
    pub fn play_queue(&mut self, allow_skips: bool) {
        let movies = std::mem::take(&mut self.queue);
        let flags = std::mem::take(&mut self.queue_flags);
        if self.disabled || movies.is_empty() {
            return;
        }
        let skippable = (0..movies.len()).map(|i| if flags.is_empty() { true } else { flags.get(i).is_none_or(|&f| f != 0) }).collect();
        self.requests.push(Request { source: Source::Queue, movies, skippable, allow_skips, streaming_music: false, pauses_music: false });
        self.cap();
    }

    /// IsMoviePlaying: 1 only while module load movies are going.
    pub fn is_playing(&self) -> bool {
        self.load_playing
    }

    pub fn add_load_movies(&mut self, game: &Path, names: &[&str]) {
        for n in names {
            Movies::add(game, &mut self.load, &mut self.shown, n);
        }
    }

    /// PlayLoadModuleMovies: with movies listed (and not disabled, nothing already
    /// going) the world timer is paused and the movies are requested; true when they were.
    pub fn play_load_movies(&mut self, clock: &mut WorldTimer) -> bool {
        if self.disabled || self.load_playing || self.load.is_empty() {
            return false;
        }
        clock.pause();
        let movies = self.load.clone();
        self.requests.push(Request { source: Source::ModuleLoad, skippable: vec![true; movies.len()], movies, allow_skips: false, streaming_music: false, pauses_music: false });
        self.load_playing = true;
        self.cap();
        true
    }

    /// The viewer played `request` (each movie reported through `played`) in `elapsed_us`.
    /// A script's movies took that long out of the world's time; the load movies paused it
    /// and WaitForMovie(1) empties the list and unpauses it.
    pub fn finish(&mut self, source: Source, elapsed_us: u64, clock: &mut WorldTimer) {
        match source {
            Source::ModuleLoad => {
                self.load.clear();
                if self.load_playing {
                    clock.unpause();
                    self.load_playing = false;
                }
            }
            Source::PlayMovie | Source::Queue => clock.advance(elapsed_us),
        }
    }

    /// The viewer takes the oldest request.
    pub fn take(&mut self) -> Option<Request> {
        if self.requests.is_empty() { None } else { Some(self.requests.remove(0)) }
    }

    /// A headless run never plays what it asks for: the newest 64 stay.
    fn cap(&mut self) {
        let excess = self.requests.len().saturating_sub(64);
        self.requests.drain(..excess);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> &'static Path {
        Path::new(match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" })
    }

    #[test]
    fn achievements_by_name() {
        assert_eq!(achievement("MalMov12"), Some(8));
        assert_eq!(achievement("permov06"), Some(2));
        assert_eq!(achievement("leclogo"), None);
    }

    #[test]
    fn the_queue_keeps_flags_for_refused_names() {
        let mut m = Movies::default();
        let dir = std::env::temp_dir().join("tsl-movies-test-game");
        std::fs::create_dir_all(dir.join("Movies")).unwrap();
        std::fs::write(dir.join("Movies").join("A.bik"), b"x").unwrap();
        assert!(m.queue_movie(&dir, "a", true));
        assert!(!m.queue_movie(&dir, "gone", false));
        assert!(!m.queue_movie(&dir, "", true));
        assert!(m.queue_movie(&dir, "a", true));
        assert_eq!(m.queue, ["a"]);
        assert_eq!(m.queue_flags, [1, 0, 1, 1]);
        m.play_queue(true);
        assert!(m.queue.is_empty() && m.queue_flags.is_empty());
        assert_eq!(m.requests.len(), 1);
        assert_eq!(m.requests[0].skippable, [true]);
        assert!(!m.is_playing());
        let _ = std::fs::remove_dir_all(dir);
        let _ = game();
    }
}
