//! The movie routines through real scripts of the install (needs the install; skipped without):
//! 006ebo's a_006danm queues DanMov02 and HypMov01 and plays the queue, 001ebo's a_end_001 and
//! a_bet3m4 call PlayMovie. The routines answer as the game's handlers do (movies.rs): a
//! request for the viewer, IsMoviePlaying 0 to any script, no effect on the world but the
//! clock the viewer reports back.

use std::path::PathBuf;

use tsl_nwscript::vm::Value;
use tsl_sim::movies::Source;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;

fn game() -> Option<PathBuf> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    game.join("chitin.key").exists().then_some(game)
}

fn runner(game: &std::path::Path, module: &str) -> Runner {
    let server = Server::load_module(game, module).unwrap();
    let defs = tsl_sim::script::definitions(game).unwrap();
    Runner::new(server, defs)
}

fn ask(r: &mut Runner, routine: &str, args: &[Value]) -> Vec<Value> {
    match r.engine_call(routine, args, 0x7f00_0000) {
        Answer::Push(v) => v,
        other => panic!("{routine}: {other:?}"),
    }
}

#[test]
fn a_script_queues_and_plays_movies() {
    let Some(game) = game() else { return };
    let mut r = runner(&game, "006ebo");
    let events = r.server.events.len();
    let seed = r.server.rand_seed;
    let mut lenient = Lenient::new(&r.scripts.defs);
    let ran = r.run_script(b"a_006danm", 0x7f00_0000, &mut lenient);
    assert!(matches!(ran, Some(Ok(()))), "{ran:?}");
    // Played and emptied: one request, the two movies in the order queued, both skippable.
    let m = &r.server.movies;
    assert!(m.queue.is_empty() && m.queue_flags.is_empty());
    assert_eq!(m.requests.len(), 1);
    let q = &m.requests[0];
    assert_eq!(q.source, Source::Queue);
    assert_eq!(q.movies, ["DanMov02", "HypMov01"]);
    assert_eq!(q.skippable, [true, true]);
    assert!(q.allow_skips);
    // Marked seen for the Movies menu.
    assert_eq!(m.shown, ["DanMov02", "HypMov01"]);
    // The script is over, so no movie is playing from its point of view, and nothing but the
    // request changed.
    assert!(!m.is_playing());
    assert_eq!(ask(&mut r, "IsMoviePlaying", &[]), [Value::Int(0)]);
    assert_eq!((r.server.events.len(), r.server.rand_seed), (events, seed));
    // The viewer plays it: the world clock moves on by the time it took.
    let before = r.server.clock.snapshot;
    let request = r.server.movies.take().unwrap();
    let Server { movies, clock, .. } = &mut r.server;
    movies.finish(request.source, 21_500_000, clock);
    assert_eq!(r.server.clock.snapshot - before, 21_500_000 * r.server.clock.scale as u64 / 100);
}

#[test]
fn play_movie_is_one_skippable_movie() {
    let Some(game) = game() else { return };
    let mut r = runner(&game, "001ebo");
    let mut lenient = Lenient::new(&r.scripts.defs);
    // a_end_001 plays permov02 the first time it runs with script parameter 1 (the movie's
    // global, 001EBO_Movie_End, guards it: it plays once).
    r.server.script_params[0] = 1;
    let ran = r.run_script(b"a_end_001", 0x7f00_0000, &mut lenient);
    assert!(matches!(ran, Some(Ok(()))), "{ran:?}");
    let requests = std::mem::take(&mut r.server.movies.requests);
    assert_eq!(requests.len(), 1);
    let q = &requests[0];
    assert_eq!(q.source, Source::PlayMovie);
    assert_eq!(q.movies, ["permov02"]);
    assert_eq!(q.skippable, [true]);
    // PlayMovie(name, 0): the music is paused for it.
    assert!(q.pauses_music && !q.streaming_music);
    assert_eq!(ask(&mut r, "GetGlobalNumber", &[Value::String("001EBO_Movie_End".into())]), [Value::Int(1)]);
    // Run again: the global stops it.
    r.run_script(b"a_end_001", 0x7f00_0000, &mut lenient);
    assert!(r.server.movies.requests.is_empty());
}

#[test]
fn the_routines_by_hand() {
    let Some(game) = game() else { return };
    let mut r = runner(&game, "006ebo");
    let s = |t: &str| Value::String(t.into());
    // A name that isn't a file is refused, an empty one too; the flag is kept all the same.
    ask(&mut r, "QueueMovie", &[s("nosuchmovie"), Value::Int(0)]);
    ask(&mut r, "QueueMovie", &[s(""), Value::Int(1)]);
    ask(&mut r, "QueueMovie", &[s("LECLOGO"), Value::Int(0)]);
    ask(&mut r, "QueueMovie", &[s("leclogo"), Value::Int(1)]);
    assert_eq!(r.server.movies.queue, ["LECLOGO"]);
    assert_eq!(r.server.movies.queue_flags, [0, 1, 0, 1]);
    ask(&mut r, "PlayMovieQueue", &[Value::Int(0)]);
    let q = r.server.movies.take().unwrap();
    // The thread reads flag i for movie i: the first flag, 0 (the refused names' flags sit in
    // front of it, which is how the game's two lists fall out of step).
    assert_eq!((q.movies.as_slice(), q.skippable.as_slice()), (&["LECLOGO".to_string()][..], &[false][..]));
    // PlayMovie of a missing file plays nothing; an existing one a request that pauses the music
    // unless the argument says it streams its own.
    ask(&mut r, "PlayMovie", &[s("nosuchmovie"), Value::Int(0)]);
    assert!(r.server.movies.take().is_none());
    ask(&mut r, "PlayMovie", &[s("permov06"), Value::Int(0)]);
    ask(&mut r, "PlayMovie", &[s("permov07"), Value::Int(1)]);
    let (a, b) = (r.server.movies.take().unwrap(), r.server.movies.take().unwrap());
    assert!(a.pauses_music && !b.pauses_music);
    assert_eq!(r.server.movies.achievements, [2, 1]);
    // malmov12 raises the game-complete global.
    ask(&mut r, "QueueMovie", &[s("malmov12"), Value::Int(1)]);
    assert_eq!(ask(&mut r, "GetGlobalNumber", &[s("GBL_GAME_COMPLETE")]), [Value::Int(1)]);
    // Disable Movies: nothing is requested.
    r.server.movies.disabled = true;
    ask(&mut r, "PlayMovie", &[s("leclogo"), Value::Int(0)]);
    ask(&mut r, "QueueMovie", &[s("leclogo"), Value::Int(0)]);
    ask(&mut r, "PlayMovieQueue", &[Value::Int(1)]);
    assert!(r.server.movies.take().is_none());
}

#[test]
fn module_load_movies_pause_the_clock_and_answer_is_playing() {
    let Some(game) = game() else { return };
    let mut r = runner(&game, "006ebo");
    let mut lenient = Lenient::new(&r.scripts.defs);
    let s = |t: &str| Value::String(t.into());
    let paused = r.server.clock.paused;
    // StartNewModule(module, waypoint, six movies): the routine lists the movies and
    // returns nothing; they play when MainLoop starts the module (StartNewModule's
    // PlayLoadModuleMovies, sim/tests/module_change.rs has the rest of the change).
    let mut args = vec![s("101per"), s("")];
    for m in ["permov01", "permov01", "nosuchmovie", "", "", ""] {
        args.push(s(m));
    }
    assert!(matches!(r.engine_call("StartNewModule", &args, 0x7f00_0000), Answer::Push(v) if v.is_empty()));
    // AddUnique and the file check: one movie listed, none requested yet.
    assert_eq!(r.server.movies.load, ["permov01"]);
    assert!(r.server.movies.requests.is_empty() && !r.server.movies.load_playing);
    assert_eq!(r.server.clock.paused, paused);
    assert_eq!(ask(&mut r, "IsMoviePlaying", &[]), [Value::Int(0)]);
    // The frame's module change plays them: the clock paused.
    r.frame(33_333, &mut lenient);
    let m = &r.server.movies;
    assert!(m.load_playing);
    assert_eq!(m.requests.len(), 1);
    assert_eq!(m.requests[0].source, Source::ModuleLoad);
    assert_eq!(m.requests[0].movies, ["permov01"]);
    assert_ne!(r.server.clock.paused, paused);
    // A script that runs while they go sees IsMoviePlaying 1.
    assert_eq!(ask(&mut r, "IsMoviePlaying", &[]), [Value::Int(1)]);
    let before = r.server.clock.snapshot;
    let q = r.server.movies.take().unwrap();
    let Server { movies, clock, .. } = &mut r.server;
    movies.finish(q.source, 9_000_000, clock);
    assert_eq!(r.server.clock.paused, paused);
    assert_eq!(r.server.clock.snapshot, before);
    assert_eq!(ask(&mut r, "IsMoviePlaying", &[]), [Value::Int(0)]);
}
