//! Listening: what a creature hears of what others say, and the dialogue event that carries it
//!
//! - **BroadcastDialog** walks the speaker's area's x-sorted list from the first object at
//! x >= speaker.x - range (a float) and stops at the first beyond speaker.x + range (or an
//! id the object array no longer holds). Each other object within the range (the squared
//! distance, a float, at most range²) that listens hears it when: listener and
//! speaker are creatures and the listener's visible-list entry for the speaker has the heard
//! bit (and, for silent talk, the seen bit or a squared distance below 100); a creature
//! listener of a speaker that isn't one within its GetListenCheckDistance (not modelled
//! here: the speakers are creatures); anything else always. A listener that hears it and
//! whose TestListenExpression (the first expression in the list whose TestString
//! matches the whole text) gives a number gets a dialogue event (CScriptEvent 7: integer 0
//! the expression's matched-string count, 1 the number, strings 1.. its matched strings 1..)
//! from the speaker, due now (AddEventDeltaTime(0, 0, speaker, listener, 10, event)).
//!
//! What is left: a pattern whose parse failed after a good one (the game frees the chain and
//! keeps the pointer: TestString would walk freed memory; the listener is marked unknown and
//! its GetLastSpeaker / GetListenPatternNumber answer "not modelled" until a modelled dialogue
//! event reaches it), a listener that isn't a creature (no event queued), a speaker that isn't a
//! creature heard by a creature (GetListenCheckDistance). The install's 4,182 scripts make their
//! 1,673 SetListenPattern calls with seven literal patterns (k_inc_generic's GEN_* shouts): the
//! expression syntax is the game's, not the content's.

use tsl_dialogue::broadcast::{BroadcastWorld, Listener, Speaker, Unknown, broadcast_dialog};
use tsl_nwscript::commands::expression::{self, Expression};
use tsl_nwscript::commands::kind;

use crate::events::{ScriptEvent, script_event};
use crate::script::Runner;
use crate::server::Server;

/// SendServerToPlayerChatMessage's volumes that reach BroadcastDialog.
pub mod volume {
    pub const TALK: i32 = 1;
    pub const SHOUT: i32 = 2;
    pub const WHISPER: i32 = 3;
    pub const SILENT_TALK: i32 = 0xd;
    pub const SILENT_SHOUT: i32 = 0xe;
}

/// SpeakString's volume (its argument) as the chat message's: whisper 1 → 3, shout 2 → 2,
/// silent talk 3 → 0xd, silent shout 4 → 0xe, anything else talk (1).
pub fn chat_volume(talk_volume: i32) -> i32 {
    match talk_volume {
        1 => volume::WHISPER,
        2 => volume::SHOUT,
        3 => volume::SILENT_TALK,
        4 => volume::SILENT_SHOUT,
        _ => volume::TALK,
    }
}

/// The range BroadcastDialog is called with for a chat volume, whether it is the silent test's
/// call, and whether the speaker must be a creature; None for a volume that doesn't broadcast.
pub fn broadcast_range(chat_volume: i32) -> Option<(f32, bool, bool)> {
    Some(match chat_volume {
        volume::TALK => (1000.0, false, false),
        volume::SHOUT => (250.0, false, false),
        volume::WHISPER => (3.0, false, true),
        volume::SILENT_TALK => (35.0, true, false),
        volume::SILENT_SHOUT => (1000.0, false, false),
        _ => return None,
    })
}

/// over the object's expressions: a number already listed has its expression
/// parsed again from the new pattern, a new number is appended (`expression::set_pattern`).
pub fn set_pattern(patterns: &mut Vec<Expression>, pattern: &[u8], number: i32) {
    expression::set_pattern(patterns, pattern, number);
}

/// What TestListenExpression gives for a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The first matching expression's number.
    Number(i32),
    NoMatch,
    /// The test reached a chain a failed parse freed: not modelled.
    Unknown,
}

/// TestListenExpression: the expressions in order, the first whose TestString
/// matches the text gives its number.
pub fn test(patterns: &[Expression], text: &[u8]) -> Heard {
    match expression::test_listen(patterns, text) {
        Ok(Some((n, _))) => Heard::Number(n),
        Ok(None) => Heard::NoMatch,
        Err(()) => Heard::Unknown,
    }
}

/// BroadcastDialog's dialogue event for a listener whose expression `number` matched with
/// `matched` (TestString's kept strings): integer 0 their count, 1 the number; strings 1.. the
/// matched strings from the second on (string 0, the conversation's resref, stays empty).
pub fn heard_event(number: i32, matched: &[Vec<u8>]) -> ScriptEvent {
    let mut strings = vec![Vec::new()];
    strings.extend(matched.iter().skip(1).cloned());
    ScriptEvent { integers: vec![matched.len() as i32, number], strings, ..ScriptEvent::new(script_event::DIALOGUE) }
}

/// `TSL_LISTEN_TRACE`: 1 each broadcast's listeners, 2 also who doesn't hear and why, 3 also
/// every object the walk passes.
fn trace_level() -> u32 {
    std::env::var("TSL_LISTEN_TRACE").ok().map_or(0, |v| v.parse().unwrap_or(1))
}

/// Who hears a broadcast and what each gets: the listener and the event (in the area list's
/// order), and the listeners whose outcome isn't modelled.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Broadcast {
    pub events: Vec<(u32, ScriptEvent)>,
    pub unknown: Vec<u32>,
}

/// CSWSObject::BroadcastDialog of `speaker` saying `text` over `range` (`silent`:
/// the silent talk's test), over the server's state: tsl-dialogue's lift (`broadcast_dialog`)
/// with what the simulation can't answer marked unknown.
pub fn broadcast(server: &Server, speaker: u32, text: &[u8], range: f32, silent: bool) -> Broadcast {
    let mut out = Broadcast::default();
    let trace = trace_level();
    let Some(area) = server.area.as_ref() else { return out };
    let Some(thing) = area.get(tsl_world::ObjectId(speaker)) else { return out };
    let who = Speaker { id: speaker, position: thing.object().position(), creature: area.creature(tsl_world::ObjectId(speaker)).is_some(), in_area: true };
    let list: Vec<tsl_nwscript::commands::nearest::Placed> =
        area.list.iter().map(|id| tsl_nwscript::commands::nearest::Placed { id: id.0, at: area.get(*id).map(|t| t.object().position()) }).collect();
    let mut world = SimListeners { server, area, list, text, trace };
    let b = broadcast_dialog(&mut world, &who, text, range, silent);
    out.unknown = b.unknown;
    for h in b.heard {
        if area.creature(tsl_world::ObjectId(h.listener)).is_some() {
            let mut strings = vec![Vec::new()];
            strings.extend(h.strings);
            out.events.push((h.listener, ScriptEvent { integers: vec![h.count, h.number], strings, ..ScriptEvent::new(script_event::DIALOGUE) }));
        } else {
            // A placeable's or door's dialogue event: not modelled.
            out.unknown.push(h.listener);
        }
    }
    out
}

/// The simulated area as BroadcastDialog reads it.
struct SimListeners<'a> {
    server: &'a Server,
    area: &'a crate::server::SimArea,
    list: Vec<tsl_nwscript::commands::nearest::Placed>,
    text: &'a [u8],
    trace: u32,
}

impl BroadcastWorld for SimListeners<'_> {
    fn list_len(&self) -> usize {
        self.list.len()
    }

    fn list_id(&self, index: usize) -> u32 {
        self.list[index].id
    }

    fn first_index_by_x(&self, x: f32) -> Option<usize> {
        tsl_nwscript::commands::nearest::first_index_by_x(&self.list, x).flatten()
    }

    fn object(&self, id: u32) -> Result<Option<Listener>, ()> {
        let thing = self.area.get(tsl_world::ObjectId(id)).ok_or(())?;
        let position = thing.object().position();
        if self.trace >= 3 {
            eprintln!("listen:   walk {id:#x} at {position:?}");
        }
        let Some(state) = self.server.state(id) else { return Ok(None) };
        // A creature the game destroyed (its DestroyObject came) is no longer in its area.
        if state.destroy_event {
            return Ok(None);
        }
        let creature = self.area.creature(tsl_world::ObjectId(id)).is_some();
        if self.trace >= 2 && creature && !state.listening {
            eprintln!("listen:   {id:#x} not listening");
        }
        Ok(Some(Listener { position, listening: state.listening, creature }))
    }

    fn visible_flags(&self, listener: u32, speaker: u32) -> Result<Option<u8>, Unknown> {
        let Some(state) = self.server.state(listener) else { return Ok(None) };
        if state.perception.visible.is_empty() && matches!(test(&state.listen_patterns, self.text), Heard::Number(_) | Heard::Unknown) {
            // A visible list the simulation never brought up to date (no perception run for the
            // creature yet): what it holds in the game isn't known.
            return Err(Unknown);
        }
        let entry = state.perception.entry(speaker);
        if self.trace >= 2 && !entry.is_some_and(|e| e.heard()) {
            eprintln!("listen:   {listener:#x} doesn't hear {speaker:#x}: entry {entry:?}");
        }
        Ok(entry.map(|e| u8::from(e.seen()) | u8::from(e.heard()) << 1))
    }

    fn listen_check_distance(&self, listener: u32) -> Result<f32, Unknown> {
        let Some(c) = self.area.creature(tsl_world::ObjectId(listener)) else {
            return Ok(0.0);
        };
        if !c.data.ranges_pending {
            return Ok(f32::from_bits(c.data.secondary_range));
        }
        Ok(20.0)
    }

    fn test_listen(&mut self, listener: u32, text: &[u8]) -> Result<Option<(i32, Vec<Vec<u8>>)>, Unknown> {
        let Some(state) = self.server.state(listener) else { return Ok(None) };
        expression::test_listen(&state.listen_patterns, text).map_err(|()| Unknown)
    }
}

/// SpeakString by `speaker` (OBJECT_SELF), or AIActionSpeak with
/// its chat volume: the broadcast's dialogue events queued, the listeners it can't model
/// marked unknown.
pub fn speak(runner: &mut Runner, speaker: u32, text: &[u8], chat_volume: i32) {
    let Some(k) = runner.object_kind(speaker) else { return };
    let Some((range, silent, creature_only)) = broadcast_range(chat_volume) else { return };
    if creature_only && k != kind::CREATURE {
        return;
    }
    purge_stale(runner);
    let b = broadcast(&runner.server, speaker, text, range, silent);
    if trace_level() >= 1 {
        let to: Vec<String> = b.events.iter().map(|(l, e)| format!("{l:#x}:{}", e.integer(1))).collect();
        eprintln!("listen: {speaker:#x} says {} at {}: {to:?} unknown {:x?}", String::from_utf8_lossy(text), runner.now().1, b.unknown);
    }
    for id in b.unknown {
        runner.server.dialogue.object_mut(id).listen_unknown = true;
    }
    let at = runner.server.clock.world_time().unwrap_or((0, 0));
    for (listener, event) in b.events {
        runner.signal(speaker, listener, event);
        let runs = runner.server.dialogue.top_runs;
        runner.server.dialogue.broadcasts.push(((listener, speaker, at.0, at.1), runs));
    }
}

/// How long a broadcast's dialogue event may wait in a replay's queue for the recorded run it
/// starts, in top-level runs. The game runs an event due now within the frame (UpdateState
/// runs the due events before each AI level), so the recording shows the listener's OnDialogue
/// within a few runs of the shout; one still waiting after more is one the game never had (the
/// simulation's visible lists differ from the game's), and left in the queue it would start a
/// later recorded OnDialogue with the wrong speaker. Counted in runs, not time, so it holds for
/// a replay on the recorded clock and on the evenly spread one alike. (The arena recordings,
/// 11:31 and 13:39, wrong speakers / not modelled of about 9,400 GetLastSpeaker each: 3 runs
/// 6 / 885 and 5 / 695; 5 runs 6 / 833 and 5 / 692; 8 runs 6 / 741 and 9 / 560; 15 runs 6 / 701
/// and 149 / 468; 40 runs 12 / 696 and 667 / 440.)
pub const STALE_RUNS: u64 = 5;

/// Drops the broadcasts' dialogue events (integer 0 the matched-string count, no resref) that
/// more than STALE_RUNS top-level runs passed without claiming.
pub fn purge_stale(runner: &mut Runner) {
    let s = &mut runner.server;
    let runs = s.dialogue.top_runs;
    let stamps = &mut s.dialogue.broadcasts;
    s.events.events.retain(|e| {
        let broadcast = e.kind == crate::events::kind::SIGNAL_EVENT
            && matches!(&e.data, crate::events::Data::Script(se) if se.kind == script_event::DIALOGUE && se.integer(0) >= 0 && se.strings.first().is_none_or(|r| r.is_empty()));
        if !broadcast {
            return true;
        }
        let key = (e.object, e.caller, e.day, e.time);
        let stamp = stamps.iter().find(|(k, _)| *k == key).map_or(runs, |&(_, r)| r);
        runs.saturating_sub(stamp) <= STALE_RUNS
    });
    let live: Vec<(u32, u32, u32, u32)> = s.events.events.iter().map(|e| (e.object, e.caller, e.day, e.time)).collect();
    stamps.retain(|(k, _)| live.contains(k));
}

/// A script run from the top for `object` (a replay runs the recording's this way): a creature's
/// OnDialogue only runs from its dialogue event, so one that no dialogue event the simulation
/// delivered started means the simulation missed the event - the fields it set aren't known.
pub fn top_level_run(runner: &mut Runner, name: &[u8], object: u32) {
    runner.server.dialogue.top_runs += 1;
    if runner.server.dialogue.delivering == Some(object) || runner.object_kind(object) != Some(kind::CREATURE) {
        return;
    }
    if crate::dialogue::on_dialog_script(runner, object).is_some_and(|s| s.eq_ignore_ascii_case(name)) {
        runner.server.dialogue.object_mut(object).listen_unknown = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volumes() {
        assert_eq!([0, 1, 2, 3, 4, 5, -1].map(chat_volume), [1, 3, 2, 0xd, 0xe, 1, 1]);
        assert_eq!(broadcast_range(0xd), Some((35.0, true, false)));
        assert_eq!(broadcast_range(3), Some((3.0, false, true)));
        assert_eq!(broadcast_range(2), Some((250.0, false, false)));
        assert_eq!(broadcast_range(8), None);
        // The ranges are the game's float constants.
        assert_eq!(35.0f32.to_bits(), 0x420c0000);
        assert_eq!(1000.0f32.to_bits(), 0x447a0000);
        assert_eq!(250.0f32.to_bits(), 0x437a0000);
        assert_eq!(3.0f32.to_bits(), 0x40400000);
    }

    #[test]
    fn patterns_replace_by_number_and_match_in_order() {
        let mut p = Vec::new();
        set_pattern(&mut p, b"GEN_I_WAS_ATTACKED", 1);
        set_pattern(&mut p, b"GEN_I_AM_DEAD", 3);
        set_pattern(&mut p, b"GEN_COMBAT_ACTIVE", 15);
        assert_eq!(test(&p, b"GEN_COMBAT_ACTIVE"), Heard::Number(15));
        assert_eq!(test(&p, b"gen_i_am_dead"), Heard::Number(3));
        // The whole text: no prefix or suffix match.
        assert_eq!(test(&p, b"GEN_I_AM_DEAD2"), Heard::NoMatch);
        assert_eq!(test(&p, b"GEN_I_AM"), Heard::NoMatch);
        // The same number again has its pattern parsed again where it stands.
        set_pattern(&mut p, b"GEN_ATTACK_MY_TARGET", 1);
        assert_eq!(p.len(), 3);
        assert_eq!((p[0].number, p[0].parsed.as_slice()), (1, &b"gen_attack_my_target"[..]));
        assert_eq!(test(&p, b"GEN_I_WAS_ATTACKED"), Heard::NoMatch);
        // The first match wins.
        set_pattern(&mut p, b"gen_combat_active", 20);
        assert_eq!(test(&p, b"GEN_COMBAT_ACTIVE"), Heard::Number(15));
        // The expression syntax (tsl-nwscript's expression.rs), in the list's order.
        let mut q = Vec::new();
        set_pattern(&mut q, b"**", 4);
        set_pattern(&mut q, b"HELLO", 5);
        assert_eq!(test(&q, b"HELLO"), Heard::Number(4));
        let mut q = Vec::new();
        set_pattern(&mut q, b"HELLO", 5);
        set_pattern(&mut q, b"a|b", 4);
        assert_eq!(test(&q, b"HELLO"), Heard::Number(5));
        assert_eq!(test(&q, b"b"), Heard::Number(4));
        assert_eq!(test(&q, b"other"), Heard::NoMatch);
        // A pattern whose parse failed after a good one: the game's chain is freed.
        set_pattern(&mut q, b"(unclosed", 4);
        assert_eq!(test(&q, b"other"), Heard::Unknown);
        assert_eq!(test(&q, b"HELLO"), Heard::Number(5), "the first expression answers before it");
        assert_eq!(test(&[], b"x"), Heard::NoMatch);
    }

    /// BroadcastDialog's event from the matched strings: their count, the number, and the strings
    /// from the second on (a literal's: the text once more).
    #[test]
    fn the_heard_event_carries_the_matched_strings() {
        let e = heard_event(15, &[b"GEN_COMBAT_ACTIVE".to_vec(), b"GEN_COMBAT_ACTIVE".to_vec()]);
        assert_eq!((e.integers.clone(), e.strings.clone()), (vec![2, 15], vec![Vec::new(), b"GEN_COMBAT_ACTIVE".to_vec()]));
        let e = heard_event(2, &[b"hi there".to_vec(), b"hi ".to_vec(), b"there".to_vec()]);
        assert_eq!((e.integers.clone(), e.strings.clone()), (vec![3, 2], vec![Vec::new(), b"hi ".to_vec(), b"there".to_vec()]));
    }
}
