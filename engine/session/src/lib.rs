//! tsl-session: what sits below the game's messages.
//!
//! Beside it (wave 2): the [`transport::Transport`] trait with [`memory::MemoryTransport`] for tests
//! the [`owner::Owner`] and [`owner::Outbound`] traits, and the BNX frame registry [`bnx`] with its
//! protocol version. The TCP implementation is [`tcp::TcpTransport`]
//! (net.rs's accept, connect, read and write threads, moved here: wave 4, `net_transport = session`).

pub mod netlayer;
pub mod bnx;
pub mod memory;
pub mod owner;
pub mod tcp;
pub mod transport;
pub mod predict;
pub mod admin;
/// Project Redemption's standalone co-op frames (host and guest engines, no game executable).
pub mod coop;
