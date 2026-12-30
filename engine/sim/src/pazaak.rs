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
    pub opponent: u32,
    pub opens: Vec<Open>,
}

const NO_OBJECT: u32 = 0x7f00_0000;
/// `PT_PAZAAKCARDS` slot for Mebla Dule's `g_i_pazcard_020` (*Pazaak Card Double*, `ModelVariation = 20`).
pub const MEBLA_DOUBLE_CARD_SLOT: usize = 0x13;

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
    c.opponent = opponent;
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
    let mebla_before = if won && script.eq_ignore_ascii_case("k_pazend_mebla") {
        Some(tsl_nwscript::commands::globals::get_value_number(&runner.server.globals, b"202TEL_Mebla").1)
    } else {
        None
    };
    if !script.is_empty() {
        let mut lenient = Lenient::new(&runner.scripts.defs);
        runner.run_script(script.as_bytes(), NO_OBJECT, &mut lenient);
    }
    // Pure vanilla `207tel_s.rim/k_pazend_mebla.ncs` omitted the pre-dialogue `202TEL_Mebla`
    // increment (unlike TSLRCM / `202tel_s.rim`), leaving `202TEL_Mebla == 2` on the 3rd win
    // so `mebla.dlg` `StartingList` missed `202TEL_Mebla == 3` (`E7`) and fell through to `E6`.
    // Checking `after == 2` (unchanged by `k_pazend_mebla`) fixes vanilla cleanly without
    // double-incrementing when TSLRCM's `k_pazend_mebla` already bumped `2 -> 3`.
    if mebla_before == Some(2) {
        let after = tsl_nwscript::commands::globals::get_value_number(&runner.server.globals, b"202TEL_Mebla").1;
        if after == 2 {
            tsl_nwscript::commands::globals::set_value_number(&mut runner.server.globals, b"202TEL_Mebla", 3);
        }
    }
}

/// Reconciles pre-fix saves where `202TEL_Mebla == 4` (Mebla Dule beaten) yet `pazaak_cards[0x13]`
/// (*Pazaak Card Double*, `g_i_pazcard_020`) is still `0`. Idempotent once owned.
pub fn reconcile_207tel_mebla_card(runner: &mut Runner) {
    let beaten = tsl_nwscript::commands::globals::get_value_number(&runner.server.globals, b"202TEL_Mebla").1;
    if beaten < 4 {
        return;
    }
    let Some(table) = runner.server.party.table.as_mut() else {
        return;
    };
    if table.pazaak_cards.len() < 23 {
        table.pazaak_cards.resize(23, 0);
    }
    if table.pazaak_cards[MEBLA_DOUBLE_CARD_SLOT] == 0 {
        table.pazaak_cards[MEBLA_DOUBLE_CARD_SLOT] = 1;
        runner.server.summary_received.push(b"Pazaak Card Double".to_vec());
        runner.server.summary_events.push((7, 0));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogue::{self, PLAYER};
    use crate::script::{Lenient, Quiet};
    use crate::server::Server;
    use tsl_nwscript::commands::globals;

    fn game_dir() -> Option<std::path::PathBuf> {
        [
            std::env::var_os("REDEMPTION_GAME_DIR").map(std::path::PathBuf::from),
            std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from),
            Some(std::path::PathBuf::from(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II")),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").exists())
    }

    #[test]
    fn mebla_third_victory_immediately_awards_double_card_and_item_received_notice() {
        let Some(game) = game_dir() else { return };
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        let mut server = Server::load_module(&game, "207tel").expect("load 207tel");
        // Ensure PC + PartyTable with 23 zeroed card slots exist so CreateItemOnObject -> add_pazaak_card runs.
        let pc_id = server.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.object.tag = b"exile_pc".to_vec();
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.object.max_hp = 100;
        pc.object.current_hp = 100;
        server.register_creature(pc, None);
        server.party.creatures.push(pc_id.0);
        server.party.controlled = Some(pc_id.0);
        server.party.table = Some(tsl_formats::save::PartyTable {
            pc_name: "Exile".into(),
            credits: 500,
            components: 0,
            chemicals: 0,
            swoop_times: [0; 3],
            xp_pool: 0,
            seconds_played: 0,
            controlled_npc: -1,
            solo_mode: false,
            cheat_used: 0,
            members: Vec::new(),
            puppets: Vec::new(),
            npcs: Vec::new(),
            puppets_available: Vec::new(),
            influence: vec![50; 12],
            ai_state: 0,
            follow_state: 0,
            galaxy_map: None,
            pazaak_cards: vec![0; 23],
            pazaak_side_deck: vec![-1; 10],
            tutorials_shown: Vec::new(),
            last_gui_panel: 0,
            cost_multipliers: Vec::new(),
            journal_sort_order: 0,
            journal: Vec::new(),
            feedback_log: Vec::new(),
            dialogue_log: Vec::new(),
            combat_log: Vec::new(),
        });

        let mut runner = Runner::new(server, defs);
        let mebla = runner
            .server
            .area
            .as_ref()
            .unwrap()
            .list
            .iter()
            .find_map(|&oid| {
                runner
                    .server
                    .area
                    .as_ref()
                    .unwrap()
                    .creature(oid)
                    .filter(|c| c.data.object.tag.eq_ignore_ascii_case(b"mebla"))
                    .map(|_| oid.0)
            })
            .expect("Mebla Dule must exist in 207tel");
        runner.server.dialogue.client_known_below = u32::MAX;

        // Play & win 3 consecutive matches against Mebla Dule!
        for win_num in 1..=3u8 {
            globals::set_value_boolean(&mut runner.server.globals, b"G_Paz_JustPlayed", 1);
            play(&mut runner, 1, "k_pazend_mebla".to_string(), 40, false, mebla);
            let _ = take_opens(&mut runner);
            finish(&mut runner, true, 40);

            // Start Mebla's post-match conversation (as k_pazend_mebla's ActionStartConversation does).
            let mut lenient = Lenient::new(&runner.scripts.defs);
            assert!(dialogue::start(&mut runner, &mut lenient, mebla, pc_id.0, "mebla", 0));
            let shown = runner
                .server
                .dialogue
                .owned(mebla)
                .and_then(|d| d.shown.as_ref())
                .map(|s| s.entry)
                .expect("Mebla entry shown");

            if win_num < 3 {
                assert_eq!(shown, 6, "Win #{win_num} must enter E6 (Well done! Care to play again?)");
                assert_eq!(
                    globals::get_value_number(&runner.server.globals, b"202TEL_Mebla").1,
                    win_num,
                    "202TEL_Mebla must increment to {win_num} on win #{win_num}"
                );
                // End conversation cleanly via R0 ("No thanks") before next match.
                dialogue::advance(&mut runner, &mut Quiet, true, 30_000);
                dialogue::reply(&mut runner, &mut Quiet, mebla, PLAYER, 3);
                dialogue::close_finished(&mut runner, &mut Quiet);
            } else {
                // On the 3rd victory, Mebla MUST IMMEDIATELY enter E7 ("Whew! Three in a row!"),
                // advance through empty R11 -> E8 ("Here - why don't you take it.") -> empty R12 (`a_mebla_beaten`),
                // set `202TEL_Mebla == 4`, add `g_i_pazcard_020` to `pazaak_cards[0x13]`, and emit Item Received!
                assert_eq!(shown, 7, "Win #3 must IMMEDIATELY enter E7 (Whew! Three in a row!)");
                runner.server.summary_events.clear();
                runner.server.summary_received.clear();

                // Advance E7 -> R11 -> E8
                dialogue::advance(&mut runner, &mut Quiet, true, 30_000);
                dialogue::reply(&mut runner, &mut Quiet, mebla, PLAYER, 0);
                let e8 = runner
                    .server
                    .dialogue
                    .owned(mebla)
                    .and_then(|d| d.shown.as_ref())
                    .map(|s| s.entry);
                assert_eq!(e8, Some(8), "R11 must advance to E8 (Here - why don't you take it.)");

                // Advance E8 -> R12 (`a_mebla_beaten`)
                dialogue::advance(&mut runner, &mut Quiet, true, 30_000);
                dialogue::reply(&mut runner, &mut Quiet, mebla, PLAYER, 0);
                dialogue::close_finished(&mut runner, &mut Quiet);

                assert_eq!(
                    globals::get_value_number(&runner.server.globals, b"202TEL_Mebla").1,
                    4,
                    "a_mebla_beaten must set 202TEL_Mebla = 4"
                );
                let cards = &runner.server.party.table.as_ref().unwrap().pazaak_cards;
                assert_eq!(
                    cards[MEBLA_DOUBLE_CARD_SLOT], 1,
                    "Mebla's Double card (g_i_pazcard_020, slot 0x13) must be added to party pazaak_cards"
                );
                assert!(
                    runner.server.summary_events.contains(&(7, 0)),
                    "Item Received status summary event (7, 0) must fire, got {:?}",
                    runner.server.summary_events
                );
                assert!(
                    runner
                        .server
                        .summary_received
                        .iter()
                        .any(|n| String::from_utf8_lossy(n).contains("Double")),
                    "summary_received must list Pazaak Card Double, got {:?}",
                    runner.server.summary_received
                );
            }
        }
    }

    #[test]
    fn reconcile_207tel_mebla_card_restores_missing_double_card_idempotently() {
        let mut s = Server::blank_for_test();
        let _ = globals::add(&mut s.globals, b"202TEL_Mebla", globals::KIND_NUMBER);
        globals::set_value_number(&mut s.globals, b"202TEL_Mebla", 4);
        s.party.table = Some(tsl_formats::save::PartyTable {
            pc_name: String::new(),
            credits: 0,
            components: 0,
            chemicals: 0,
            swoop_times: [0; 3],
            xp_pool: 0,
            seconds_played: 0,
            controlled_npc: -1,
            solo_mode: false,
            cheat_used: 0,
            members: Vec::new(),
            puppets: Vec::new(),
            npcs: Vec::new(),
            puppets_available: Vec::new(),
            influence: Vec::new(),
            ai_state: 0,
            follow_state: 0,
            galaxy_map: None,
            pazaak_cards: Vec::new(),
            pazaak_side_deck: Vec::new(),
            tutorials_shown: Vec::new(),
            last_gui_panel: 0,
            cost_multipliers: Vec::new(),
            journal_sort_order: 0,
            journal: Vec::new(),
            feedback_log: Vec::new(),
            dialogue_log: Vec::new(),
            combat_log: Vec::new(),
        });
        let mut r = Runner::new(s, tsl_nwscript::nss::Definitions::parse("").unwrap());

        reconcile_207tel_mebla_card(&mut r);
        assert_eq!(r.server.party.table.as_ref().unwrap().pazaak_cards[MEBLA_DOUBLE_CARD_SLOT], 1);
        assert_eq!(r.server.summary_events, vec![(7, 0)]);
        assert_eq!(r.server.summary_received, vec![b"Pazaak Card Double".to_vec()]);

        // Second call is a no-op!
        r.server.summary_events.clear();
        r.server.summary_received.clear();
        reconcile_207tel_mebla_card(&mut r);
        assert_eq!(r.server.party.table.as_ref().unwrap().pazaak_cards[MEBLA_DOUBLE_CARD_SLOT], 1);
        assert!(r.server.summary_events.is_empty());
    }
}
