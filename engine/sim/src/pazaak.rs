//! The screens are the viewer's: PlayPazaak leaves an [`Open`] for it (`take_opens`) and the
//! viewer ends the game with [`finish`].

use tsl_items::World;
use tsl_nwscript::vm::Value;

use crate::items::SimItems;
use crate::script::{Answer, Lenient, Runner};

/// CSWGuiPazaakStart's arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    /// The row of pazaakdecks.2da the opponent's side deck comes from.
    pub deck: i32,
    /// The most the player can wager: the script's maximum, held to the credits he has.
    pub max_wager: i32,
    /// The tutorial windows are on.
    pub tutorial: bool,
    /// The opponent's object (0x7f000000: none), for his name.
    pub opponent: u32,
}

/// The client's record.
#[derive(Clone, Debug, Default)]
pub struct Client {
    pub active: bool,
    pub end_script: String,
    pub wager: i32,
    pub result: i32,
    pub deck: i32,
    pub opens: Vec<Open>,
}

const NO_OBJECT: u32 = 0x7f00_0000;

/// : a game put up, unless one is on.
pub fn play(runner: &mut Runner, deck: i32, end_script: String, max_wager: i32, tutorial: bool, opponent: u32) {
    if runner.server.pazaak.active {
        return;
    }
    runner.server.pazaak.active = true;
    let pc = runner.server.party.controlled_creature();
    let mut wager = max_wager;
    if runner.object_kind(pc).is_some() && wager > 0 {
        let gold = SimItems::new(runner).gold(pc).unwrap_or(0);
        wager = wager.min(gold);
    }
    let c = &mut runner.server.pazaak;
    c.result = 0;
    c.wager = wager;
    c.end_script = end_script;
    c.deck = deck;
    c.opens.push(Open { deck, max_wager: wager, tutorial, opponent });
}

/// The screens the scripts have asked for since the last call.
pub fn take_opens(runner: &mut Runner) -> Vec<Open> {
    std::mem::take(&mut runner.server.pazaak.opens)
}

/// : the game over. `won` is the result the script reads
/// afterwards, `wager` what was staked: a win adds it to the credits, a loss takes it (not below
/// 0), and the end script runs on nobody.
pub fn finish(runner: &mut Runner, won: bool, wager: i32) {
    let c = &mut runner.server.pazaak;
    c.result = i32::from(won);
    c.wager = wager;
    c.active = false;
    let pc = runner.server.party.controlled_creature();
    if runner.object_kind(pc).is_some() && wager > 0 {
        let mut world = SimItems::new(runner);
        if let Ok(gold) = world.gold(pc) {
            let new = if won { gold + wager } else { (gold - wager).max(0) };
            if new != gold {
                let _ = world.set_gold(pc, new);
            }
        }
    }
    let script = runner.server.pazaak.end_script.clone();
    if !script.is_empty() {
        let mut lenient = Lenient::new(&runner.scripts.defs);
        runner.run_script(script.as_bytes(), NO_OBJECT, &mut lenient);
    }
}

/// The routines: PlayPazaak(nOpponentPazaakDeck, sEndScript, nMaxWager, bShowTutorial = 0, oOpponent
/// = OBJECT_INVALID) and GetLastPazaakResult.
pub fn answer(runner: &mut Runner, name: &str, a: &[Value]) -> Option<Answer> {
    match name {
        "PlayPazaak" => {
            let (Some(Value::Int(deck)), Some(Value::String(script)), Some(Value::Int(max))) = (a.first(), a.get(1), a.get(2)) else {
                return Some(Answer::NotModelled("arguments of unexpected types"));
            };
            let tutorial = match a.get(3) {
                Some(Value::Int(t)) => *t != 0,
                _ => false,
            };
            let opponent = match a.get(4) {
                Some(Value::Object(o)) => *o,
                _ => NO_OBJECT,
            };
            play(runner, *deck, script.clone(), *max, tutorial, opponent);
            Some(Answer::Push(Vec::new()))
        }
        "GetLastPazaakResult" => Some(Answer::Push(vec![Value::Int(runner.server.pazaak.result)])),
        _ => None,
    }
}
