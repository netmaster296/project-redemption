//! What happens to the title menu's music, event by event.
//!
//! Options and Load Game's screen itself leave the music alone. The functions are app_flow.rs's lifts; this file is
//! the order they are called in, over a small state (`app_flow::App`), so a test can pin what each event does.

use crate::app_flow::{self, App, Host};

/// StartMenuMusic's arguments everywhere: the unread first, the volume byte and the priority group.
pub const VOLUME: u8 = 0x7f;
pub const GROUP: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    DisplayMainMenu,
    /// The main menu's New Game, past its gate.
    NewGame,
    /// The class selection's Back.
    ClassSelectionBack,
    MoviesOpened,
    MusicOpened,
    MoviesClosed,
    MusicClosed,
    /// The character generation's Play.
    NewGamePlay,
    /// A save picked on the main menu's Load Game.
    LoadGamePicked,
    /// The developer warp's module: the load screen only.
    ModuleStarted,
    /// A module change's or a load's ShowLoadScreen with the load music asked for (--play's `show_loading`): StartLoadMusic
    /// once the picture is set; and the screen's hide, after which the module's own music takes over (the game's
    /// StopLoadMusic, runs on the module's start: the viewer stops the load music when the panel goes).
    LoadScreenShown,
    LoadScreenHidden,
}

impl Event {
    /// the game's functions the event stands for, for the log.
    pub fn exe(self) -> &'static str {
        match self {
            Event::DisplayMainMenu => "DisplayMainMenu -> StartMenuMusic(1, 0x7f, 2)",
            Event::NewGame => "New Game -> the class selection's constructor: // (\"classsel\"), ShowLoadScreen(1, 1, 0) via -> StartLoadMusic",
            Event::ClassSelectionBack => "the class selection's Back -> -> StopLoadMusic, DisplayMainMenu -> StartMenuMusic(1, 0x7f, 2)",
            Event::MoviesOpened => "Movies -> ->",
            Event::MusicOpened => "Music -> ->",
            Event::MoviesClosed => "the Movies screen's Close ->, StartMenuMusic(1, 0x7f, 2)",
            Event::MusicClosed => "the Music screen's Close ->, StartMenuMusic(1, 0x7f, 2)",
            Event::NewGamePlay => "the character generation's Play -> ->, -> StopLoadMusic, ShowLoadScreen -> StartLoadMusic -> StopMenuMusic",
            Event::LoadGamePicked => "Load Game's pick -> ->, ShowLoadScreen -> StartLoadMusic -> StopMenuMusic",
            Event::ModuleStarted => "the developer warp -> ShowLoadScreen -> StartLoadMusic -> StopMenuMusic",
            Event::LoadScreenShown => "ShowLoadScreen(fade, 1, saving) -> StartLoadMusic (app_flow_rest::show_load_screen)",
            Event::LoadScreenHidden => "HideLoadScreen -> the load music stopped",
        }
    }
}

/// The initial state: CClientExoAppInternal's constructor sets to 1, so the first StartMenuMusic starts.
pub fn initial() -> App {
    App { menu_music_due: true, ..App::default() }
}

pub fn class_selection_names(app: &mut App, table: &tsl_world::c2da::C2da, res: &mut dyn app_flow::Resources) {
    app_flow::set_load_picture(app, table, res, CLASS_SELECTION_MODULE);
    app.load_music_name = app_flow::load_music_by_module_name(table, res, CLASS_SELECTION_MODULE);
}

/// The module name the class selection's constructor passes.
pub const CLASS_SELECTION_MODULE: &[u8] = b"classsel";

pub fn show_load_screen(app: &mut App, host: &mut dyn Host, start_music: bool) {
    app_flow::show_load_screen_sound(app, host, false);
    if app.load_picture_set != 0 && !app.load_picture.is_empty() && start_music {
        app_flow::start_load_music(app, host);
    }
}

/// then StartMenuMusic(1, 0x7f, 2): what both screens' Close and the class selection's Back run.
fn due_and_start(app: &mut App, host: &mut dyn Host) {
    app.menu_music_due = true;
    app_flow::start_menu_music(app, host, VOLUME, GROUP);
}

/// with one difference the standalone has: with no menu source the engine still renders the
/// sound engine for 750 ms; there is nothing of ours to render then, so the wait is left out.
fn fade_for_screen(app: &App, host: &mut dyn Host) {
    if app.menu_music != 0 {
        app_flow::fade_menu_music_short(app, host);
    }
}

/// StartLoadMusic's first act. Its second (the load music) is the next process's: the module's own music
/// plays there, as says of the load screen.
fn stop_for_load(app: &mut App, host: &mut dyn Host) {
    if app.menu_music != 0 {
        app_flow::stop_menu_music(app, host);
    }
}

/// What the engine does to the menu music at `event`, in its order.
pub fn on_event(app: &mut App, host: &mut dyn Host, event: Event) {
    match event {
        Event::DisplayMainMenu => app_flow::start_menu_music(app, host, VOLUME, GROUP),
        // The class selection's constructor: ShowLoadScreen(1, 1, 0) starts the load music (StopMenuMusic first), and
        // own pops the request stack.
        Event::NewGame => {
            show_load_screen(app, host, true);
            host.sound_state(0, 0);
        }
        Event::ClassSelectionBack => {
            app_flow::stop_load_music(app, host);
            due_and_start(app, host);
        }
        Event::MoviesOpened | Event::MusicOpened => fade_for_screen(app, host),
        Event::MoviesClosed | Event::MusicClosed => due_and_start(app, host),
        // Play: first, StopLoadMusic before the module's ShowLoadScreen
        // whose StartLoadMusic stops a menu source (and plays the module's own load music: the next process's).
        Event::NewGamePlay => {
            fade_for_screen(app, host);
            app_flow::stop_load_music(app, host);
            stop_for_load(app, host);
        }
        Event::LoadGamePicked => {
            fade_for_screen(app, host);
            stop_for_load(app, host);
        }
        Event::ModuleStarted => stop_for_load(app, host),
        Event::LoadScreenShown => show_load_screen(app, host, true),
        Event::LoadScreenHidden => app_flow::stop_load_music(app, host),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_flow::tests::Log;
    use tsl_world::c2da::C2da;

    /// A host whose clock moves 250 ms a read, with the music's source number 1 and the file it plays.
    fn host() -> Log {
        Log { step: 250, engine: true, file_playing: b"mus_sion".to_vec(), ..Default::default() }
    }

    /// Resources that exist: none (the rows the tests read name their files).
    struct Nothing;
    impl app_flow::Resources for Nothing {
        fn exists(&mut self, _name: &[u8], _res_type: u16) -> bool {
            false
        }
    }

    /// loadscreens.2da with the classsel row's cells as the install has them (`classsel LOAD_DEFAULT MUS_MAIN`).
    fn table(row: &str) -> C2da {
        C2da::load(format!("2DA V2.0\n\n  BMPResRef MusicResRef\n{row}\nDEFAULT load_default mus_default\n").as_bytes()).unwrap()
    }

    fn classsel() -> C2da {
        table("classsel LOAD_DEFAULT MUS_MAIN")
    }

    fn run(app: &mut App, host: &mut Log, event: Event) -> Vec<String> {
        host.calls.clear();
        on_event(app, host, event);
        host.calls.clone()
    }

    /// The class selection's constructor stores the names, then New Game's event runs.
    fn new_game(app: &mut App, host: &mut Log, table: &C2da) -> Vec<String> {
        class_selection_names(app, table, &mut Nothing);
        run(app, host, Event::NewGame)
    }

    const START: [&str; 5] = ["new 0 -> 1", "looping 1 1", "volume 1 127", "group 1 2", "play 1 mus_sion 8 0 1 0"];

    /// DisplayMainMenu calls StartMenuMusic(1, 0x7f, 2): the
    /// constructor's = 1 makes the first one start `mus_sion` looped at volume 0x7f in group 2; a second finds it
    /// playing and does nothing.
    #[test]
    fn the_main_menu_starts_mus_sion_once() {
        let mut host = host();
        let mut app = initial();
        assert_eq!(run(&mut app, &mut host, Event::DisplayMainMenu), START);
        assert_eq!((app.menu_music, app.menu_music_due), (1, false));
        assert!(run(&mut app, &mut host, Event::DisplayMainMenu).is_empty(), "nothing due, the right file: left alone");
    }

    #[test]
    fn the_class_selection_stores_the_classsel_rows_picture_and_music() {
        let mut app = initial();
        class_selection_names(&mut app, &classsel(), &mut Nothing);
        assert_eq!((app.load_picture.as_slice(), app.load_music_name.as_slice(), app.load_picture_set), (&b"LOAD_DEFAULT"[..], &b"MUS_MAIN"[..], 1));
        // A table without the row falls to the DEFAULT row (load_classsel does not exist).
        let mut app = initial();
        class_selection_names(&mut app, &table("other a b"), &mut Nothing);
        assert_eq!((app.load_picture.as_slice(), app.load_music_name.as_slice()), (&b"load_default"[..], &b"mus_default"[..]));
    }

    #[test]
    fn new_game_fades_the_menu_music_out_and_plays_the_load_music() {
        let mut host = host();
        let mut app = initial();
        on_event(&mut app, &mut host, Event::DisplayMainMenu);
        let calls = new_game(&mut app, &mut host, &classsel());
        assert_eq!(
            calls,
            ["state 4 0", "fade 1 500", "render", "render", "free 1", "new 1 -> 2", "looping 2 1", "group 2 2", "play 2 MUS_MAIN 8 0 1 0", "state 0 0"]
        );
        assert_eq!((app.menu_music, app.load_music), (0, 2));
    }

    /// With no load music name the menu music still stops (StartLoadMusic's first act) and no stream
    /// starts: StartLoadMusic selects state 3; ShowLoadScreen's state 4 needs a name.
    #[test]
    fn a_row_without_music_still_stops_the_menu_music_and_plays_nothing() {
        let mut host = host();
        let mut app = initial();
        on_event(&mut app, &mut host, Event::DisplayMainMenu);
        // (A `****` cell reads as not found and falls to the DEFAULT row's music, as GetLoadMusicByModuleName does; the empty
        // name is what a module name of "" gives.)
        class_selection_names(&mut app, &classsel(), &mut Nothing);
        app.load_music_name.clear();
        let calls = run(&mut app, &mut host, Event::NewGame);
        assert_eq!(calls, ["fade 1 500", "render", "render", "free 1", "state 3 0", "state 0 0"]);
        assert_eq!((app.menu_music, app.load_music), (0, 0));
    }

    #[test]
    fn back_stops_the_load_music_and_starts_mus_sion_afresh() {
        let mut host = host();
        let mut app = initial();
        on_event(&mut app, &mut host, Event::DisplayMainMenu);
        new_game(&mut app, &mut host, &classsel());
        let calls = run(&mut app, &mut host, Event::ClassSelectionBack);
        assert_eq!(calls, ["stop 2 0", "free 2", "new 0 -> 3", "looping 3 1", "volume 3 127", "group 3 2", "play 3 mus_sion 8 0 1 0"]);
        assert_eq!((app.menu_music, app.load_music, app.menu_music_due), (3, 0, false));
    }

    #[test]
    fn a_second_new_game_does_the_same() {
        let mut host = host();
        let mut app = initial();
        on_event(&mut app, &mut host, Event::DisplayMainMenu);
        new_game(&mut app, &mut host, &classsel());
        run(&mut app, &mut host, Event::ClassSelectionBack);
        let calls = new_game(&mut app, &mut host, &classsel());
        assert_eq!(
            calls,
            ["state 4 0", "fade 3 500", "render", "render", "free 3", "new 1 -> 4", "looping 4 1", "group 4 2", "play 4 MUS_MAIN 8 0 1 0", "state 0 0"]
        );
    }

    /// A load screen with no picture does not reach StartLoadMusic: the menu music stays.
    #[test]
    fn a_load_screen_without_a_picture_leaves_the_music() {
        let mut host = host();
        let mut app = initial();
        on_event(&mut app, &mut host, Event::DisplayMainMenu);
        app.load_music_name = b"MUS_MAIN".to_vec();
        app.load_picture_set = 1;
        assert_eq!(run(&mut app, &mut host, Event::NewGame), ["state 4 0", "state 0 0"]);
        assert_eq!((app.menu_music, app.load_music), (1, 0));
    }

    /// Movies and Music: fades the source over 0x9c4 (2500) ms, renders until 0x2ee (750) ms have gone
    /// and stops it (Stop(0)); the source is kept. Their Close sets due and StartMenuMusic plays it again.
    #[test]
    fn movies_and_music_fade_the_source_and_their_close_plays_it_again() {
        for (open, close) in [(Event::MoviesOpened, Event::MoviesClosed), (Event::MusicOpened, Event::MusicClosed)] {
            let mut host = host();
            let mut app = initial();
            on_event(&mut app, &mut host, Event::DisplayMainMenu);
            // 250 ms a read: reads at 0 (start), 0, 250, 500, 750: three renders.
            assert_eq!(run(&mut app, &mut host, open), ["fade 1 2500", "render", "render", "render", "stop 1 0"]);
            assert_eq!(app.menu_music, 1, "the source is kept");
            assert_eq!(run(&mut app, &mut host, close), ["play 1 mus_sion 8 0 1 1"]);
            assert!(!app.menu_music_due);
        }
    }

    #[test]
    fn play_stops_the_load_music() {
        let mut host = host();
        let mut app = initial();
        on_event(&mut app, &mut host, Event::DisplayMainMenu);
        new_game(&mut app, &mut host, &classsel());
        assert_eq!(run(&mut app, &mut host, Event::NewGamePlay), ["stop 2 0", "free 2"]);
        assert_eq!((app.menu_music, app.load_music), (0, 0));
        assert!(run(&mut app, &mut host, Event::NewGamePlay).is_empty(), "nothing left to stop");
    }

    #[test]
    fn a_loaded_game_fades_then_frees_the_menu_source() {
        let mut host = host();
        let mut app = initial();
        on_event(&mut app, &mut host, Event::DisplayMainMenu);
        let calls = run(&mut app, &mut host, Event::LoadGamePicked);
        assert_eq!(calls, ["fade 1 2500", "render", "render", "render", "stop 1 0", "fade 1 500", "render", "render", "free 1"]);
        assert_eq!(app.menu_music, 0);
        assert!(run(&mut app, &mut host, Event::LoadGamePicked).is_empty());
    }

    /// The developer warp starts the load screen with no fade of its own: StopMenuMusic alone.
    #[test]
    fn the_developer_warp_only_stops_it() {
        let mut host = host();
        let mut app = initial();
        on_event(&mut app, &mut host, Event::DisplayMainMenu);
        assert_eq!(run(&mut app, &mut host, Event::ModuleStarted), ["fade 1 500", "render", "render", "free 1"]);
    }

    /// The whole of one session as the user meets it: the menu, New Game, a class, Back, New Game again, Play. `mus_sion`
    /// twice (the menu, and after Back), MUS_MAIN twice (each New Game), every source freed by the end.
    #[test]
    fn a_session_plays_the_menu_and_the_load_music_in_turn() {
        let mut host = host();
        let mut app = initial();
        let mut all = vec![run(&mut app, &mut host, Event::DisplayMainMenu)];
        all.push(new_game(&mut app, &mut host, &classsel()));
        all.push(run(&mut app, &mut host, Event::ClassSelectionBack));
        all.push(new_game(&mut app, &mut host, &classsel()));
        all.push(run(&mut app, &mut host, Event::NewGamePlay));
        let calls: Vec<&String> = all.iter().flatten().collect();
        let plays = |name: &str| calls.iter().filter(|c| c.starts_with("play ") && c.contains(name)).count();
        let frees = calls.iter().filter(|c| c.starts_with("free ")).count();
        assert_eq!((plays("mus_sion"), plays("MUS_MAIN"), frees), (2, 2, 4));
        assert_eq!((app.menu_music, app.load_music), (0, 0));
    }
}
