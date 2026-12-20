//! The guest's receive path: the client side of the game's protocol (
//! "ClientWorld").
//!
//! - `read`: CSWMessage's read state as the client's handlers see it (the object id read that
//! keeps bit 31, the CExoLocString read, the overflow and underflow tests).
//! - `consume`: for a server-to-player frame, how many bytes the game's handler
//! consumes, applying nothing. The DLL's
//! `client_decode` shadow compares it with the game.
//! - `decode`: the same reading, keeping the values: the 5/1 envelope and its 'U', 'A', 'D' and 'W' records as the
//! writers' structs (`update::UpdateObject`, `update::CreateBody`, `world::Deletion`), the 5/2 and 3/8 messages, and
//! `Decoded::apply_prefix` / `apply_all` through a `ClientWorld`.
//! - `creature_apply`: the creature's 'U' record as the client applies it, over an `UpdateHost`; its 'A' and
//! 'D' records, SetPlayerCreature and over a `LifeHost`.
//! - `journal_apply`: the journal's messages (0x1c/6, 7, 8, 9, 0xc) applied over a `JournalHost`.
//! - `player_record`: the 'I' record read as the client reads it and applied, over a `PlayerHost`.
//! - `debug_info`: the creature debug record the pop-up panel hands on: the
//! lines it appends to the in-game GUI's message buffer, in the game's order, over a `DebugHost`.
//! - `session_apply`: the load bar (major 0x2c), the module message's time of day, pause and release, the sound
//! object messages and the party message as the client applies them, over a `SessionHost`.
//! - `world`: the `ClientWorld` trait, the interface the decoded messages are applied through
//! (wave 3); `recording`: a `ClientWorld` that records its calls, for tests.
//! - `feedback`, `cc_text` and `cc_text_more`: the CC messages (major 0x12): the decoder, and the handler
//! every case as steps; `message_log`: CGuiInGame's message buffers those steps and the save fill; `standalone`: the
//! client functions this crate holds whole (tools/progress.py reads it).
//! - `sheet_msgs`: the pop-up panel (0x24), the ambient sound setters (0x28), the character sheet messages (0x15) and
//! the item message 5/8, over `WorldHost`, with their own list of what is held whole.

pub mod appearance_apply;
pub mod cc_text;
pub mod cc_text_more;
pub mod consume;
pub mod creature_apply;
pub mod decode;
pub mod door_apply;
pub mod feedback;
pub mod message_log;
pub mod object_host;
pub mod placeable_apply;
pub mod read;
pub mod recording;
pub mod session_apply;
pub mod sheet_msgs;
pub mod trigger_apply;
pub mod world;
pub mod world_host;

pub use consume::{ClientView, Consumed, consumed, consumed_with};
pub use decode::{Decoded, DecodeError, Message, Reason, Record, RecordValue, decode, decode_object_control, decode_update, decode_with};
pub use recording::{ClientCall, RecordingClient};
pub use world::ClientWorld;
