//! KOTOR II's client/server protocol, the server-to-player side.
//!
//! The player-to-server side is `toserver`: CSWSMessage::HandlePlayerToServer* (the inputs a
//! client sends: attack, cast, use, talk, equip,...) over a `Server` trait, which the runtime
//! (inputs.rs) implements over the game and tsl-sim over its simulation.

pub mod area;
pub mod cc;
pub mod client;
pub mod ids;
pub mod framelog;
pub mod loc;
pub mod player_update;
pub mod players;
pub mod rest;
pub mod schedule;
pub mod small;
pub mod stages;
pub mod toserver;
pub mod update;
pub mod write;

pub use write::{Reader, Writer};
