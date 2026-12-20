//! `--gui pazaak[:DECK[:WAGER]]` (gui_pazaak.rs): PlayPazaak called through the script host over a
//! save, as a conversation's script calls it, and the screens it opens.

use tsl_gui::mem::MemWorld;
use tsl_gui::world::Res;
use tsl_nwscript::vm::Value;
use tsl_sim::script::Runner;

use crate::gui::ResHost;
use crate::gui_pazaak::{PazaakUi, seed, settle};
use crate::menu_data;

pub struct PazaakStandalone {
    pub ui: PazaakUi,
    pub runner: Runner,
}

impl PazaakStandalone {
    pub fn open(w: &mut MemWorld<ResHost>, game: &std::path::Path, save: &std::path::Path, arg: Option<&str>) -> Result<PazaakStandalone, String> {
        let stop = |e: tsl_gui::world::Stop| e.to_string();
        let mut runner = menu_data::runner_for_save(game, save)?;
        let mut parts = arg.unwrap_or("").split(':');
        let deck: i32 = parts.next().and_then(|d| d.parse().ok()).unwrap_or(12);
        let wager: i32 = parts.next().and_then(|d| d.parse().ok()).unwrap_or(0);
        let pc = runner.server.party.controlled_creature();
        runner.engine_call("PlayPazaak", &[Value::Int(deck), Value::String(String::new()), Value::Int(wager)], pc);
        let mut ui = PazaakUi::new(seed(false));
        let mut tables = menu_data::Tables::default();
        for open in tsl_sim::pazaak::take_opens(&mut runner) {
            ui.open(w, &mut runner, &mut tables, open).map_err(stop)?;
        }
        let mut s = PazaakStandalone { ui, runner };
        s.print_log();
        Ok(s)
    }

    fn print_log(&mut self) {
        settle(&mut self.ui, &mut self.runner);
        for line in self.ui.take_log() {
            println!("ui: {line}");
        }
    }

    pub fn input(&mut self, w: &mut MemWorld<ResHost>, event: u32) -> Res<()> {
        let r = self.ui.input(w, &mut self.runner, event);
        self.print_log();
        r
    }

    pub fn mouse_moved(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.ui.mouse_moved(w)
    }

    pub fn click(&mut self, w: &mut MemWorld<ResHost>, down: bool) -> Res<Option<String>> {
        let r = self.ui.click(w, &mut self.runner, down);
        self.print_log();
        r
    }

    pub fn frame(&mut self, w: &mut MemWorld<ResHost>, dt: f32) -> Res<()> {
        let r = self.ui.advance(w, &mut self.runner, dt);
        self.print_log();
        r
    }
}
