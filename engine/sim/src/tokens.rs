//! The talk table's tokens in the simulation: tsl-dialogue's `tokens` (StringTokens.2da as
//! CTlkTable::OpenFile reads it, the custom tokens, ParseStr and CSWTlkTable::GetTokenValue) over
//! the server (`Server::tokens`).
//!
//! - The table is read once with the server's resources (the client opens the talk table at
//! start-up) and kept across module changes; UnloadModule's ClearCustomTokens (lifecycle.rs)
//! empties the custom tokens, a saved module's Module.ifo (Mod_IsSaveGame set) sets its
//! Mod_Tokens again as LoadModuleStart reads them (server.rs `read_ifo`), and a module left and
//! come back to keeps the ones above 9 SaveModuleIFOStart wrote (`Stash::tokens`).
//! - SetCustomToken sets a number above 9 (host.rs).

use std::rc::Rc;

use tsl_dialogue::tokens::{Calendar, Facts, Subject, TokenWorld, Tokens};
use tsl_resman::ResMan;
use tsl_world::loc::Talk;

use crate::script::Runner;

/// The race and class names GetTokenValue's cases fetch: CSWRace's +0 Name, +4 ConverName and
/// +8 ConverNameLower, CSWClass's +0 Name and +4 Lower, as CSWRules' loaders fill them
/// (tsl-world's rules_load: LoadRaceInfo, LoadClassInfo).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    pub races: Vec<[i32; 3]>,
    pub classes: Vec<[i32; 2]>,
}

/// The names from the resources' racialtypes.2da and classes.2da.
pub fn names(resman: &ResMan) -> Names {
    use tsl_world::rules_load::{Files, load_classes, load_races};
    let mut src = Files(|name: &str| resman.read(name, tsl_formats::ResType(2017)).ok().flatten());
    let races = load_races(&mut src).map(|v| v.iter().map(|r| [r.name, r.conver_name, r.conver_name_lower]).collect()).unwrap_or_default();
    let classes = load_classes(&mut src, &|_| true).map(|v| v.iter().map(|c| [c.name, c.lower]).collect()).unwrap_or_default();
    Names { races, classes }
}

/// StringTokens.2da through the resources (an empty table without one).
pub fn load(resman: &ResMan) -> Tokens {
    let Ok(Some(bytes)) = resman.read("stringtokens", tsl_formats::ResType(2017)) else { return Tokens::default() };
    match tsl_world::c2da::C2da::load(&bytes) {
        Ok(table) => Tokens::load(&table),
        Err(_) => Tokens::default(),
    }
}

/// GetTokenValue's world over the simulation, the token object being `subject`.
pub struct SimTokens<'a> {
    pub runner: &'a mut Runner,
    pub subject: Option<u32>,
}

impl SimTokens<'_> {
    fn talk(&mut self) -> Option<Rc<tsl_world::talk::TalkTable>> {
        crate::dialogue::talk_table(self.runner)
    }
}

impl TokenWorld for SimTokens<'_> {
    fn subject(&mut self) -> Subject {
        let Some(id) = self.subject else { return Subject::None };
        if self.runner.server.token_names.is_none() {
            self.runner.server.token_names = Some(Rc::new(names(&self.runner.server.resman)));
        }
        let s = &self.runner.server;
        let Some(c) = s.area.as_ref().and_then(|a| a.creature(tsl_world::ObjectId(id))) else { return Subject::NotCreature };
        let stats = &c.data.stats;
        let names = s.token_names.clone().unwrap_or_default();
        let race = names.races.get(stats.race as usize);
        let slot = &stats.rules.classes[0];
        let class = (slot.class != 0xff).then(|| names.classes.get(slot.class as usize).map(|k| (k[0], k[1]))).flatten();
        Subject::Creature(Facts {
            race_conver: race.map_or(-1, |r| r[1]),
            race_conver_lower: race.map_or(-1, |r| r[2]),
            race_name: race.map_or(-1, |r| r[0]),
            subrace: stats.subrace.clone(),
            class,
            level: slot.level,
            good_evil: stats.good_evil as i16,
        })
    }

    fn simple_string(&mut self, strref: u32) -> Vec<u8> {
        match self.talk() {
            Some(t) => t.fetch(strref, 0),
            None => Vec::new(),
        }
    }

    fn pc_name(&mut self) -> Vec<u8> {
        // The table's PT_PCNAME (a String of the GFF's bytes, one char each).
        let name: Vec<u8> = self.runner.server.party.table.as_ref().map(|t| t.pc_name.chars().map(|c| c as u32 as u8).collect()).unwrap_or_default();
        if !name.is_empty() {
            return name;
        }
        // CreateParty's tail: an empty name is the player's first name, then a space and the
        // last name when it has one.
        let pc = crate::dialogue::player_creature(self.runner);
        match crate::dialogue::creature_names(self.runner, pc) {
            Some((first, last, _)) if !last.is_empty() => format!("{first} {last}").into_bytes(),
            Some((first, _, _)) => first.into_bytes(),
            None => Vec::new(),
        }
    }

    fn calendar(&mut self) -> Calendar {
        let s = &self.runner.server;
        let (day, _) = s.clock.world_time().unwrap_or((0, 0));
        let (year, month, _) = crate::clock::WorldTimer::calendar(day);
        let hour = s.clock.now().map_or(0, |t| t.hour);
        Calendar { year, month, hour, dawn: s.module.start.dawn_hour, dusk: s.module.start.dusk_hour }
    }

    fn bounty(&mut self) -> i32 {
        self.runner.server.globals.get(b"300NAR_Bounty", tsl_nwscript::commands::globals::Kind::Number)
    }

    fn mouse_swapped(&mut self) -> bool {
        false
    }

    fn key_text(&mut self, _event: i32, _which: i32) -> Option<Vec<u8>> {
        None
    }
}

/// CSWTlkTable::GetObjectGender (0x7feec0) of a creature: its stats' gender, 0 above 1 or for
/// anything that isn't a creature.
pub fn object_gender(runner: &Runner, id: u32) -> u8 {
    let g = runner.server.area.as_ref().and_then(|a| a.creature(tsl_world::ObjectId(id))).map_or(0, |c| c.data.stats.gender);
    if g > 1 { 0 } else { g }
}

/// ParseStr on `text` as a conversation's GUI leaves the talk table (the player's creature, its
/// gender, the check bit clear): the reading time's text.
pub fn parse_for_dialogue(runner: &mut Runner, text: &[u8]) -> Vec<u8> {
    let pc = crate::dialogue::player_creature(runner);
    let subject = runner.object_kind(pc).is_some().then_some(pc);
    let mut tokens = std::mem::take(&mut runner.server.tokens);
    tokens.gender = subject.map_or(0, |id| object_gender(runner, id));
    tokens.check_bit = false;
    let parsed = tsl_dialogue::tokens::parse_str(text, &mut tokens, &mut SimTokens { runner, subject });
    runner.server.tokens = tokens;
    parsed.unwrap_or_else(|| text.to_vec())
}
