//! The start-up sequence before the main menu: leclogo
//! then obsidianent, each queued with AddMovieToMovieQueue(name, 1) (skippable) and played by
//! . The queue takes only movies that are files in the Movies
//! folder; "Disable Movies" ([Game Options], read by CClientExoApp) turns every movie path off.
//! `Disable Intro Movies` is not read by the engine
//! so the user's ini key under [Display Options] changes nothing here either; `--no-intro`
//! skips the sequence for tests. After the movies BeginIntro shows the legal screen
//! (CSWGuiLegalScreen, 2000 ms: gui_legal.rs; `--gui legal` shows it alone).

use std::path::{Path, PathBuf};

use crate::movie_ini::MovieOptions;
use crate::movie_player::{Audio, Item, Report, Script, play_headless, play_window};

#[derive(Default, Debug)]
pub struct Flags {
    /// --intro: play it in a headless (--screenshot) run too.
    pub force: bool,
    /// --no-intro.
    pub off: bool,
    /// --movie-shot NAME@SECONDS=FILE and --movie-skip NAME@SECONDS (headless).
    pub script: Script,
}

impl Flags {
    /// One option of the command line; true when it was one of these.
    pub fn take(&mut self, arg: &str, it: &mut std::slice::Iter<String>) -> Result<bool, String> {
        let mut value = |what: &str| it.next().cloned().ok_or_else(|| format!("{what} needs a value"));
        let at = |text: &str, what: &str| -> Result<(String, f64, Option<String>), String> {
            let (movie, rest) = text.split_once('@').ok_or_else(|| format!("{what} wants NAME@SECONDS"))?;
            let (secs, file) = match rest.split_once('=') {
                Some((s, f)) => (s, Some(f.to_string())),
                None => (rest, None),
            };
            Ok((movie.to_string(), secs.parse().map_err(|e| format!("{what}: {e}"))?, file))
        };
        match arg {
            "--intro" => self.force = true,
            "--no-intro" => self.off = true,
            "--movie-shot" => {
                let (m, t, f) = at(&value("--movie-shot")?, "--movie-shot")?;
                self.script.shots.push((m, t, PathBuf::from(f.ok_or("--movie-shot wants NAME@SECONDS=FILE.png")?)));
            }
            "--movie-input" => {
                let (m, t, f) = at(&value("--movie-input")?, "--movie-input")?;
                let event = f.ok_or("--movie-input wants NAME@SECONDS=EVENT (0x10, 0x11, 0x4d, 0x4e)")?;
                let event = event.strip_prefix("0x").map_or_else(|| event.parse::<u32>(), |h| u32::from_str_radix(h, 16)).map_err(|e| format!("--movie-input: {e}"))?;
                self.script.events.push((m, t, event));
            }
            "--movie-skip" => {
                let (m, t, _) = at(&value("--movie-skip")?, "--movie-skip")?;
                self.script.skips.push((m, t));
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

/// BeginIntro's queue: the two movies that are files, both skippable.
pub fn sequence(game: &Path) -> Vec<Item> {
    ["leclogo", "obsidianent"].into_iter().filter(|n| tsl_sim::movies::movie_file_exists(game, n)).map(|n| Item { name: n.into(), skippable: true }).collect()
}

/// Runs the sequence when it is due: a window, or (`headless`) only when `--intro` asks.
pub fn run(game: &Path, flags: &Flags, headless: bool, size: (u32, u32)) -> Result<Option<Report>, String> {
    if flags.off || (headless && !flags.force) {
        return Ok(None);
    }
    let options = MovieOptions::load(game);
    if options.disable_intro_key {
        println!("intro: the ini has Disable Intro Movies=1 under [Display Options]; the engine does not read it, so the intro plays");
    }
    if options.disable_movies {
        println!("intro: Disable Movies is set ([Game Options]): no movie plays");
        // The queue is empty; BeginIntro still shows the legal screen after it.
        if !headless {
            crate::gui::run_legal(game, size.0, size.1)?;
        }
        return Ok(None);
    }
    let items = sequence(game);
    println!("intro: BeginIntro queues {}", items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(", "));
    let report = if headless {
        play_headless(game, items, size, &flags.script)?
    } else {
        play_window(game, items, Audio::Device(crate::movie::movie_gain(game, None)), size, false)?
    };
    report.print();
    // BeginIntro then shows CSWGuiLegalScreen (2000 ms) unless the window was closed (the quit
    // flag ); the window run only, as the headless run has no screen to hold.
    let closed = report.movies.iter().any(|m| matches!(&m.end, crate::movie_player::End::Skipped(why) if *why == "window closed"));
    if !headless && !closed {
        println!("intro: the legal screen ({} ms)", crate::gui_legal::HOLD_MS);
        crate::gui::run_legal(game, size.0, size.1)?;
    }
    println!("intro: done, the main menu follows");
    Ok(Some(report))
}
