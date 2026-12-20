//! - **PrintFloat**: pops the float, then by argc the width (default 18; 18 and above
//! 18, below 0 0), the decimals (default 9; 10 and above 9, below 0 0) and a flag (default 0); it
//! Formats the printf format ("%%%1d.%02df\n" below a width of 10, "%%%2d.%02df\n" from 10, each with
//! "PRINTFLOAT2: " in front when the flag is set) and **prints nothing**: the print is compiled out.
//! - **WriteTimestampedLogEntry**: pops the string; CExoDebug::GetCurrentTimestamp; the
//! write is compiled out too.
//! - **RandomName**: CSWNameGen, LoadNameTable("names"), GetRandomName(0) (tsl-world
//! chargen.rs `random_name`: rand in its order), UnloadNameTable; pushes the name (-2000 when the
//! push fails). TSL's install has no names.ltr: LoadNameTable fails and GetRandomName reads the
//! table's letter count through the missing resource, so a host without the table declines.
//! - **GetStringByStrRef**: pops the strref; CTlkTable::Fetch(strref, &text, 0) on the
//! talk table; pushes the text.
//! - **TestStringAgainstPattern**: pops the pattern, then the string; a CSWSExpression
//! parses the pattern (its answer ignored)
//! CSWSExpression::TestString(&string, 1) (expression.rs), pushed (1 or 0); the destructor.
//! - **GetMatchedSubstring**: pops the index; OBJECT_SELF's object (GetGameObject)
//! copies its matched strings; an index in 0..count gives that string, else
//! ""; pushed.
//! - **FloatingTextStrRefOnCreature** (525) / **FloatingTextStringOnCreature** (526): pops
//! the strref (the text), the creature, then with argc 3 or more "broadcast to faction" (default 1)
//! object of type 5 with an AsSWSObject: a CSWCCMessageData with the object id (0) and
//! integer 9 = 0x5d with integer 0 the strref (0x5e with string 0 the text); **only when broadcast is
//! 0** and GetClientObjectByObjectId finds the creature's player: SendServerToPlayerCCMessage(player
//! 0xb, data, 0); the data is freed. With broadcast set (nwscript.nss' default) nothing is sent.
//! - **SendMessageToPC**: an argc other than 2 is -2001 at once (nothing popped); pops
//! the object, then the text; a creature gets a CSWCCMessageData with string 0 the text through
//! CSWSCreature::SendFeedbackMessage(0xcc, data).
//! - **PlayPazaak**: pops the deck, the end script, the wager, with argc 4 or more the
//! tutorial flag (default 0), with argc 5 or more the opponent (default OBJECT_INVALID); (deck
//! &script, wager, tutorial!= 0, opponent) on the client app (the pazaak screen: tsl-pazaak).
//! - **UnlockAllSongs**: no pops; CExoIni's write of "UnlockedPlanetSongs" = "2047"
//! (CExoString(0x7ff)) in "Game Options" of ".\swkotor2.ini".
//! - **SetTime**: pops the hour, minute, second and millisecond; on the world
//! timer (tsl-events timer.rs), GetWorldTime(&day, &time) after it, then on
//! the module (not checked for null: no module is left to the game).

use super::INVALID;
use super::expression::{self, Expression};
use super::presentation::{Done, POP_FAILED, Stack};
use super::script_routines::Handler;
use crate::vm::Value;

/// The routines.
pub mod routine {
    pub const PRINT_STRING: u16 = 1;
    pub const PRINT_FLOAT: u16 = 2;
    pub const SET_TIME: u16 = 12;
    pub const TEST_STRING_AGAINST_PATTERN: u16 = 177;
    pub const GET_MATCHED_SUBSTRING: u16 = 178;
    pub const GET_TRANSITION_TARGET: u16 = 198;
    pub const GET_STRING_BY_STRREF: u16 = 239;
    pub const RANDOM_NAME: u16 = 249;
    pub const PLAY_PAZAAK: u16 = 364;
    pub const SEND_MESSAGE_TO_PC: u16 = 374;
    pub const FLOATING_TEXT_STRREF_ON_CREATURE: u16 = 525;
    pub const FLOATING_TEXT_STRING_ON_CREATURE: u16 = 526;
    pub const WRITE_TIMESTAMPED_LOG_ENTRY: u16 = 560;
    pub const UNLOCK_ALL_SONGS: u16 = 855;
}

/// (address, size, routines, 0xfffff82f immediates, 0xfffff830 immediates, what).
pub const HANDLERS: &[Handler] = &[
    Handler { address: 0x0068_f260, size: 361, routines: &[1], pop_codes: 2, push_codes: 0, name: "PrintString" },
    Handler { address: 0x0068_eef0, size: 451, routines: &[2], pop_codes: 4, push_codes: 0, name: "PrintFloat" },
    Handler { address: 0x0069_2a00, size: 245, routines: &[12], pop_codes: 4, push_codes: 0, name: "SetTime" },
    Handler { address: 0x0069_5210, size: 340, routines: &[177], pop_codes: 1, push_codes: 1, name: "TestStringAgainstPattern" },
    Handler { address: 0x0068_3570, size: 326, routines: &[178], pop_codes: 1, push_codes: 1, name: "GetMatchedSubstring" },
    Handler { address: 0x0068_a950, size: 345, routines: &[198], pop_codes: 1, push_codes: 1, name: "GetTransitionTarget" },
    Handler { address: 0x0068_8b60, size: 267, routines: &[239], pop_codes: 1, push_codes: 1, name: "GetStringByStrRef" },
    Handler { address: 0x0068_f640, size: 292, routines: &[249], pop_codes: 0, push_codes: 1, name: "RandomName" },
    Handler { address: 0x0068_e880, size: 391, routines: &[364], pop_codes: 5, push_codes: 0, name: "PlayPazaak" },
    Handler { address: 0x0069_0a90, size: 354, routines: &[374], pop_codes: 3, push_codes: 0, name: "SendMessageToPC" },
    Handler { address: 0x0067_9310, size: 724, routines: &[525, 526], pop_codes: 4, push_codes: 0, name: "FloatingTextStrRefOnCreature / FloatingTextStringOnCreature" },
    Handler { address: 0x0068_f120, size: 210, routines: &[560], pop_codes: 1, push_codes: 0, name: "WriteTimestampedLogEntry" },
    Handler { address: 0x0069_ba00, size: 252, routines: &[855], pop_codes: 0, push_codes: 0, name: "UnlockAllSongs" },
];

/// The handler for a routine.
pub fn handler_of(routine: u16) -> Option<&'static Handler> {
    HANDLERS.iter().find(|h| h.routines.contains(&routine))
}

pub const PRINT_STRING_TAGGED: &str = "PRINTSTRING: %s\n";
pub const PRINT_STRING_PLAIN: &str = "%s\n";
pub const SONGS_FILE: &str = ".\\swkotor2.ini";
pub const SONGS_SECTION: &str = "Game Options";
pub const SONGS_KEY: &str = "UnlockedPlanetSongs";
pub const SONGS_VALUE: i32 = 0x7ff;
/// The name table RandomName loads.
pub const NAME_TABLE: &str = "names";
/// SendMessageToPC's feedback message, and the floating texts' message kinds (integer 9) and CC
/// message (major 0xb).
pub const FEEDBACK_MESSAGE: i32 = 0xcc;
pub const FLOATING_STRREF: i32 = 0x5d;
pub const FLOATING_STRING: i32 = 0x5e;
pub const FLOATING_MESSAGE: i32 = 0xb;

/// What a floating text carries.
#[derive(Clone, Debug, PartialEq)]
pub enum Floating {
    StrRef(i32),
    Text(String),
}

/// GetTransitionTarget's object, by the casts it takes.
#[derive(Clone, Debug, PartialEq)]
pub enum Transition {
    Trigger { flags: u8, linked_to: String },
    /// AsSWSDoor (no trigger).
    Door,
    /// Neither.
    Other,
}

/// What a handler does, in the order the engine calls.
#[derive(Clone, Debug, PartialEq)]
pub enum TextCall {
    Log { text: String },
    /// A line the handler builds and never writes: what a
    /// host may note.
    Unwritten { text: String },
    /// SendServerToPlayerCCMessage(player, 0xb, data, 0): the floating text over `object`.
    FloatingText { player: u32, object: u32, text: Floating },
    /// CSWSCreature::SendFeedbackMessage(0xcc, data with string 0 the text).
    Feedback { creature: u32, text: String },
    /// on the client app: the pazaak game.
    Pazaak { deck: i32, script: String, wager: i32, tutorial: bool, opponent: u32 },
    /// CExoIni's write of `value` under `section`/`key` in `file` (UnlockAllSongs).
    WriteIni { file: &'static str, section: &'static str, key: &'static str, value: String },
    /// on the world timer.
    SetTime { hour: i32, minute: i32, second: i32, millisecond: i32 },
    /// on the module: the time of day sent.
    TimeOfDay { day: u32, time: u32 },
}

/// What the handlers ask of the world, each one of the game's functions or fields.
pub trait TextEnv {
    /// The byte at is 0: PrintString writes the log.
    fn logging(&mut self) -> bool;
    /// CTlkTable::Fetch(strref, &text, 0): the entry's text; None when the host can't read it.
    fn talk_table(&mut self, strref: i32) -> Option<String>;
    /// CSWNameGen over "names": GetRandomName(0); None when the table doesn't load (the game then
    /// reads through the missing resource).
    fn random_name(&mut self) -> Option<String>;
    /// OBJECT_SELF's object (GetGameObject of the commands' +8): its matched strings, None for
    /// no object.
    fn matched_strings(&mut self) -> Option<Vec<String>>;
    /// GetGameObject(id): None when there is no object.
    fn transition(&mut self, id: u32) -> Option<Transition>;
    /// CSWSModule::GetWaypoint(&tag).
    fn waypoint(&mut self, tag: &str) -> u32;
    /// on the module.
    fn object_by_tag(&mut self, tag: &str) -> u32;
    /// on the door: the linked door's id, None for none.
    fn linked_door(&mut self, door: u32) -> Option<u32>;
    /// is an object of type 5 with an AsSWSObject.
    fn floating_target(&mut self, id: u32) -> bool;
    /// CServerExoApp::GetClientObjectByObjectId(id): its player id (+4), None for none.
    fn client_player(&mut self, id: u32) -> Option<u32>;
    /// GetCreatureByGameObjectID(id) is not null.
    fn creature(&mut self, id: u32) -> bool;
    /// GetWorldTimer's GetWorldTime: (day, time of day).
    fn world_time(&mut self) -> (u32, u32);
    /// CServerExoApp::GetModule is not null.
    fn has_module(&mut self) -> bool;
    /// Make the call.
    fn call(&mut self, call: TextCall);
}

/// Why a handler's lift leaves the call to the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Declined {
    /// The host can't answer (the talk table, the name table).
    Unknown,
    /// The parse writes through a null tail (expression.rs' NULL_SPLICE), or the test walks a freed
    /// chain: the game faults.
    Faults,
    /// SetTime's module call on a null module.
    NoModule,
}

fn pop<T>(v: Option<T>) -> Result<T, Done> {
    v.ok_or(Done { code: POP_FAILED, push: None })
}

fn ok() -> Done {
    Done { code: 0, push: None }
}

fn push(v: Value) -> Done {
    Done { code: 0, push: Some(v) }
}

type R = Result<Result<Done, Declined>, Done>;

/// Run the handler of `routine` with `argc` arguments: None for a routine this module does not hold;
/// Some(Err) where the lift leaves the call to the game.
pub fn run(routine: u16, argc: i32, stack: &mut dyn Stack, env: &mut dyn TextEnv) -> Option<Result<Done, Declined>> {
    use routine::*;
    let r = match routine {
        PRINT_STRING => print_string(argc, stack, env),
        PRINT_FLOAT => print_float(argc, stack, env),
        WRITE_TIMESTAMPED_LOG_ENTRY => timestamped(stack, env),
        RANDOM_NAME => match env.random_name() {
            Some(name) => Ok(Ok(push(Value::String(name)))),
            None => Ok(Err(Declined::Unknown)),
        },
        GET_STRING_BY_STRREF => string_by_strref(stack, env),
        TEST_STRING_AGAINST_PATTERN => test_pattern(stack),
        GET_MATCHED_SUBSTRING => matched_substring(stack, env),
        GET_TRANSITION_TARGET => transition_target(stack, env),
        FLOATING_TEXT_STRREF_ON_CREATURE | FLOATING_TEXT_STRING_ON_CREATURE => floating_text(routine, argc, stack, env),
        SEND_MESSAGE_TO_PC => send_message(argc, stack, env),
        PLAY_PAZAAK => pazaak(argc, stack, env),
        UNLOCK_ALL_SONGS => {
            env.call(TextCall::WriteIni { file: SONGS_FILE, section: SONGS_SECTION, key: SONGS_KEY, value: SONGS_VALUE.to_string() });
            Ok(Ok(ok()))
        }
        SET_TIME => set_time(stack, env),
        _ => return None,
    };
    Some(match r {
        Ok(Ok(d)) | Err(d) => Ok(d),
        Ok(Err(why)) => Err(why),
    })
}

/// PrintString's line: "PRINTSTRING: " in front for a second argument of 1.
pub fn print_string_line(text: &str, tag: i32) -> String {
    if tag == 1 { format!("PRINTSTRING: {text}\n") } else { format!("{text}\n") }
}

fn print_string(argc: i32, stack: &mut dyn Stack, env: &mut dyn TextEnv) -> R {
    let text = pop(stack.string())?;
    let tag = if argc < 2 { 0 } else { pop(stack.int())? };
    let line = print_string_line(&text, tag);
    let written = env.logging();
    env.call(if written { TextCall::Log { text: line } } else { TextCall::Unwritten { text: line } });
    Ok(Ok(ok()))
}

/// PrintFloat's width, decimals and flag as the handler clamps them (argc picks the defaults).
///
/// the game's two compares in a row (18 and above 18, then below 0 0; 10 and above 9, then below 0 0)
/// are clamps. Not `if w >= 18 { 18 } else { w.max(0) }`: rustc 1.99.0's optimizer drops that one's
/// first branch (500 came back 500; the release tests caught it).
pub fn print_float_arguments(width: Option<i32>, decimals: Option<i32>) -> (i32, i32) {
    (width.unwrap_or(18).clamp(0, 18), decimals.unwrap_or(9).clamp(0, 9))
}

/// The printf format PrintFloat builds (and never uses): "%<width>.<decimals, two digits>f\n", with
/// "PRINTFLOAT2: " in front for the flag. `%1d` and `%2d` print the width alike for 0..=18.
pub fn print_float_format(width: i32, decimals: i32, flag: i32) -> String {
    let prefix = if flag != 0 { "PRINTFLOAT2: " } else { "" };
    format!("{prefix}%{width}.{decimals:02}f\n")
}

/// What [`print_float_format`] would print for `value` (C's `%*.*f` of the float as a double): the line
/// a host may note, since the engine writes nothing.
pub fn print_float_line(value: f32, width: i32, decimals: i32, flag: i32) -> String {
    let prefix = if flag != 0 { "PRINTFLOAT2: " } else { "" };
    format!("{prefix}{:>w$.d$}\n", value as f64, w = width as usize, d = decimals as usize)
}

fn print_float(argc: i32, stack: &mut dyn Stack, env: &mut dyn TextEnv) -> R {
    let value = pop(stack.float())?;
    let width = if argc < 2 { None } else { Some(pop(stack.int())?) };
    let decimals = if argc < 3 { None } else { Some(pop(stack.int())?) };
    let flag = if argc < 4 { 0 } else { pop(stack.int())? };
    let (width, decimals) = print_float_arguments(width, decimals);
    env.call(TextCall::Unwritten { text: print_float_line(value, width, decimals, flag) });
    Ok(Ok(ok()))
}

fn timestamped(stack: &mut dyn Stack, env: &mut dyn TextEnv) -> R {
    let text = pop(stack.string())?;
    env.call(TextCall::Unwritten { text });
    Ok(Ok(ok()))
}

fn string_by_strref(stack: &mut dyn Stack, env: &mut dyn TextEnv) -> R {
    let strref = pop(stack.int())?;
    match env.talk_table(strref) {
        Some(text) => Ok(Ok(push(Value::String(text)))),
        None => Ok(Err(Declined::Unknown)),
    }
}

/// The script string as the game's CExoString bytes (Latin-1).
fn bytes(s: &str) -> Vec<u8> {
    s.chars().map(|c| c as u32 as u8).collect()
}

/// TestStringAgainstPattern's answer: a new expression (number 0) parses the pattern, then
/// TestString(text, 1); None where the game faults.
pub fn test_string_against_pattern(pattern: &str, text: &str) -> Option<i32> {
    let mut e = Expression::new(0);
    if e.parse(&bytes(pattern)) == expression::error::NULL_SPLICE {
        return None;
    }
    match e.test(&bytes(text), true) {
        Ok(found) => Some(found.is_some() as i32),
        Err(()) => None,
    }
}

fn test_pattern(stack: &mut dyn Stack) -> R {
    let pattern = pop(stack.string())?;
    let text = pop(stack.string())?;
    match test_string_against_pattern(&pattern, &text) {
        Some(v) => Ok(Ok(push(Value::Int(v)))),
        None => Ok(Err(Declined::Faults)),
    }
}

fn matched_substring(stack: &mut dyn Stack, env: &mut dyn TextEnv) -> R {
    let index = pop(stack.int())?;
    let text = env.matched_strings().and_then(|m| usize::try_from(index).ok().and_then(|i| m.get(i).cloned())).unwrap_or_default();
    Ok(Ok(push(Value::String(text))))
}

fn transition_target(stack: &mut dyn Stack, env: &mut dyn TextEnv) -> R {
    let id = pop(stack.object())?;
    let target = match env.transition(id) {
        Some(Transition::Trigger { flags: 2, linked_to }) => env.waypoint(&linked_to),
        Some(Transition::Trigger { linked_to, .. }) => env.object_by_tag(&linked_to),
        Some(Transition::Door) => env.linked_door(id).unwrap_or(INVALID),
        Some(Transition::Other) | None => INVALID,
    };
    Ok(Ok(push(Value::Object(target))))
}

fn floating_text(routine: u16, argc: i32, stack: &mut dyn Stack, env: &mut dyn TextEnv) -> R {
    let text = if routine == routine::FLOATING_TEXT_STRREF_ON_CREATURE { Floating::StrRef(pop(stack.int())?) } else { Floating::Text(pop(stack.string())?) };
    let object = pop(stack.object())?;
    let broadcast = if argc < 3 { 1 } else { pop(stack.int())? };
    if env.floating_target(object)
        && broadcast == 0
        && let Some(player) = env.client_player(object)
    {
        env.call(TextCall::FloatingText { player, object, text });
    }
    Ok(Ok(ok()))
}

fn send_message(argc: i32, stack: &mut dyn Stack, env: &mut dyn TextEnv) -> R {
    if argc != 2 {
        return Err(Done { code: POP_FAILED, push: None });
    }
    let creature = pop(stack.object())?;
    let text = pop(stack.string())?;
    if env.creature(creature) {
        env.call(TextCall::Feedback { creature, text });
    }
    Ok(Ok(ok()))
}

fn pazaak(argc: i32, stack: &mut dyn Stack, env: &mut dyn TextEnv) -> R {
    let deck = pop(stack.int())?;
    let script = pop(stack.string())?;
    let wager = pop(stack.int())?;
    let tutorial = if argc > 3 { pop(stack.int())? } else { 0 };
    let opponent = if argc > 4 { pop(stack.object())? } else { INVALID };
    env.call(TextCall::Pazaak { deck, script, wager, tutorial: tutorial != 0, opponent });
    Ok(Ok(ok()))
}

fn set_time(stack: &mut dyn Stack, env: &mut dyn TextEnv) -> R {
    let hour = pop(stack.int())?;
    let minute = pop(stack.int())?;
    let second = pop(stack.int())?;
    let millisecond = pop(stack.int())?;
    if !env.has_module() {
        return Ok(Err(Declined::NoModule));
    }
    env.call(TextCall::SetTime { hour, minute, second, millisecond });
    let (day, time) = env.world_time();
    env.call(TextCall::TimeOfDay { day, time });
    Ok(Ok(ok()))
}

#[cfg(test)]
mod tests;
