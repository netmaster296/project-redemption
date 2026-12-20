//! A new game in 001EBO for the unit tests that need the install (skipped without it): the
//! tests of the six places that read a creature's hit points (`hp_reads_tests`).

use std::path::PathBuf;

use tsl_formats::ResType;
use tsl_world::ObjectId;
use tsl_world::chargen::{Character, Rand, Tables};

use crate::area::Thing;
use crate::script::{Lenient, Runner};
use crate::server::Server;

fn game() -> Option<PathBuf> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    if !game.join("chitin.key").exists() {
        eprintln!("no install; skipped");
        return None;
    }
    Some(game)
}

/// A new game's 001EBO as its load leaves it, and its lenient observer.
pub(crate) fn new_game() -> Option<(Runner, Lenient)> {
    let game = game()?;
    let res = crate::lifecycle::base_resources(&game).ok()?;
    let t = Tables::load(|name| res.read(name, ResType(2017)).ok().flatten()).ok()?;
    let mut c = Character::class_selection(&t, &mut Rand(11)).remove(4);
    c.quick(&t);
    c.set_name(b"Meetra Surik")?;
    let defs = crate::script::definitions(&game).ok()?;
    let mut r = Runner::new(Server::new_game(&game, "001EBO", &c.bic(&t), 0).ok()?, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    crate::load::run_load(&mut r, 0, &mut lenient);
    Some((r, lenient))
}

/// A creature of the area that is not in the party (HK-50's droid, a placed creature).
pub(crate) fn outsider(r: &Runner) -> u32 {
    let area = r.server.area.as_ref().unwrap();
    area.list.iter().map(|i| i.0).find(|&id| r.creature_of(id).is_some() && !r.party_member(id)).expect("a creature outside the party")
}

/// The save's raw CurrentHitPoints and the live current points of a creature, set.
pub(crate) fn set_hit_points(r: &mut Runner, id: u32, raw: i16, live: i32) {
    let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) else { panic!("no creature {id:#x}") };
    c.data.current_hit_points_read = raw;
    c.data.object.set_current_hp(live);
    c.data.object.bonus_hp = 0;
}
