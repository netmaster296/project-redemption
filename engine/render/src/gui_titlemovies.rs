use std::path::Path;

use tsl_gui::mem::MemWorld;
use tsl_gui::world::{Mem, Res};

use crate::gui::{Controls, ResHost};
use crate::gui_menu::{EV_ACCEPT, EV_BACK};
use crate::gui_menu::{self, Rows};
use crate::movie_ini::MovieOptions;

/// The tags CSWGuiTitleMovies's constructor loads.
const LOADS: [&str; 8] = ["LB_MOVIES", "LBL_TITLE", "BTN_BACK", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LBL_UNLOCKED", "LBL_UNLOCKED_VALUE"];

/// A movie of the list: its name (the 2da row), the button's text and its sort key.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub strref: u32,
    pub order: i32,
}

/// The entries PopulateMovies makes for `rows` ((label, strrefname, alwaysshow, order) per
/// movies.2da row), given which files exist and the shown bits; and the row count.
pub fn entries(rows: &[(String, u32, bool, i32)], exists: &dyn Fn(&str) -> bool, options: &MovieOptions) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for (row, (name, strref, always, order)) in rows.iter().enumerate() {
        if !exists(name) || !(*always || options.is_shown(row)) {
            continue;
        }
        // Inserted before the first entry whose order is greater: ascending, ties in file order.
        let at = out.iter().position(|e| e.order > *order).unwrap_or(out.len());
        out.insert(at, Entry { name: name.clone(), strref: *strref, order: *order });
    }
    out
}

/// movies.2da as (label, strrefname, alwaysshow, order) rows.
pub fn table(host: &ResHost) -> Vec<(String, u32, bool, i32)> {
    let Some(t) = host.res.read("movies", "2da").ok().flatten().and_then(|d| tsl_formats::twoda::TwoDA::parse(&d).ok()) else { return Vec::new() };
    let num = |r: usize, c: &str| t.get(r, c).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    (0..t.rows()).map(|r| (t.row_labels[r].clone(), num(r, "strrefname") as u32, num(r, "alwaysshow") == 1, num(r, "order") as i32)).collect()
}

/// The panel's input event 0x2e.
pub const EV_CLOSE_2: u32 = 0x2e;
/// The movies the menu's entry events play are skippable.
pub const PLAYS_SKIPPABLE: bool = true;
/// What an entry without a movie name plays.
pub const NAMELESS_PLAYS: &str = "credits";

/// What the menu did with a click or an input event.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// : this movie started.
    Play(String),
    /// virtual method / BTN_BACK: the menu closes, with the click sound.
    Close,
    /// virtual method on 0x2d: the click sound only (the event goes on to the list).
    Click,
}

/// The menu's controls and the entries they stand for.
#[derive(Clone, Debug, Default)]
pub struct Menu {
    pub entries: Vec<Entry>,
    /// The entry buttons, in the list's order.
    pub rows: Vec<u32>,
    pub list: u32,
    pub back: u32,
}

impl Menu {
    /// for an entry: its movie, "credits" when it has no name.
    pub fn play(&self, index: usize) -> Option<Outcome> {
        let e = self.entries.get(index)?;
        Some(Outcome::Play(if e.name.is_empty() { NAMELESS_PLAYS.to_string() } else { e.name.clone() }))
    }

    /// A button released (event 0x27): an entry plays its movie, BTN_BACK closes.
    pub fn clicked(&self, control: u32) -> Option<Outcome> {
        if control == self.back {
            return Some(Outcome::Close);
        }
        self.play(self.rows.iter().position(|&r| r == control)?)
    }

    /// The panel's virtual method for a pressed input event, then the list's: `selected`
    /// is the list's selected entry. 0x28 and 0x2e close; 0x2d clicks and passes to the selected
    /// entry, whose events 0x27 and 0x2d play its movie.
    pub fn event(&self, event: u32, selected: Option<usize>) -> Option<Outcome> {
        match event {
            EV_BACK | EV_CLOSE_2 => Some(Outcome::Close),
            0x2d => Some(selected.and_then(|i| self.play(i)).unwrap_or(Outcome::Click)),
            EV_ACCEPT => self.play(selected?),
            _ => None,
        }
    }
}

/// The screen built, filled and added to the manager.
pub fn build(w: &mut MemWorld<ResHost>, game: &Path, options: &MovieOptions) -> Res<(Vec<u32>, Controls, Menu)> {
    let loads: Vec<(&str, u32)> = LOADS.iter().map(|t| (*t, 1)).collect();
    let p = gui_menu::build(w, "titlemovie_p", &loads)?;
    let rows = table(&w.host);
    let list = entries(&rows, &|n| tsl_sim::movies::movie_file_exists(game, n), options);
    let texts: Vec<Vec<u8>> = list.iter().map(|e| if e.strref == 0 { e.name.clone().into_bytes() } else { w.host.talk(e.strref) }).collect();
    let mut r = Rows::new(w, p.get("LB_MOVIES").unwrap_or(0), tsl_gui::snapshot::Class::Button, 0);
    r.set(w, &texts)?;
    gui_menu::set_text(w, &p, "LBL_UNLOCKED_VALUE", format!("{} / {}", list.len(), rows.len()).as_bytes())?;
    let m = w.manager;
    w.tcall(gui_menu::F_ADD_PANEL, m, &[p.panel, 2, 0])?;
    w.reset_scratch();
    println!("movies menu: {} of {} movies listed: {}", list.len(), rows.len(), list.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(", "));
    let menu = Menu { rows: r.rows[..list.len()].to_vec(), list: p.get("LB_MOVIES").unwrap_or(0), back: p.get("BTN_BACK").unwrap_or(0), entries: list };
    // The entries are reachable by --steps click=ROWn as the save screen's rows are.
    let mut controls = p.controls;
    controls.extend(menu.rows.iter().enumerate().map(|(i, &c)| (format!("ROW{i}"), tsl_gui::snapshot::Class::Button, c)));
    Ok((vec![p.panel], controls, menu))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listed_by_always_show_or_seen_in_order() {
        let rows = vec![("trailer".to_string(), 1, true, 1), ("a".to_string(), 2, false, 5), ("b".to_string(), 3, false, 3), ("gone".to_string(), 4, true, 2), ("credits".to_string(), 5, true, 2)];
        let mut o = MovieOptions::default();
        o.set_shown(1);
        o.set_shown(2);
        let list = entries(&rows, &|n| n != "gone", &o);
        assert_eq!(list.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["trailer", "credits", "b", "a"]);
        let none = entries(&rows, &|_| true, &MovieOptions::default());
        assert_eq!(none.len(), 3);
    }

    fn menu() -> Menu {
        let entry = |name: &str| Entry { name: name.into(), strref: 0, order: 0 };
        Menu { entries: vec![entry("trailer"), entry(""), entry("b")], rows: vec![10, 11, 12], list: 5, back: 6 }
    }

    /// : an entry plays its movie, one with no name plays "credits"; BTN_BACK (its
    /// event 0x27 calls the panel's close) and a control that is neither do what they do.
    #[test]
    fn a_click_plays_the_entry_or_closes() {
        let m = menu();
        assert_eq!(m.clicked(10), Some(Outcome::Play("trailer".into())));
        assert_eq!(m.clicked(12), Some(Outcome::Play("b".into())));
        assert_eq!(m.clicked(11), Some(Outcome::Play("credits".into())));
        assert_eq!(m.clicked(6), Some(Outcome::Close));
        assert_eq!(m.clicked(5), None);
        assert_eq!(m.clicked(99), None);
    }

    /// CSWGuiTitleMovies::virtual method: 0x28 and 0x2e close (the other events and a
    /// release do nothing); 0x27 and 0x2d reach the selected entry.
    #[test]
    fn the_back_events_close_and_accept_plays_the_selected() {
        let m = menu();
        assert_eq!(m.event(0x28, Some(0)), Some(Outcome::Close));
        assert_eq!(m.event(0x2e, None), Some(Outcome::Close));
        assert_eq!(m.event(0x27, Some(2)), Some(Outcome::Play("b".into())));
        assert_eq!(m.event(0x2d, Some(0)), Some(Outcome::Play("trailer".into())));
        assert_eq!(m.event(0x2d, None), Some(Outcome::Click));
        assert_eq!(m.event(0x27, None), None);
        assert_eq!(m.event(0x31, Some(0)), None);
    }
}
