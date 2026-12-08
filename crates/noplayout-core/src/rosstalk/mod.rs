//! RossTalk-compatible listener (PLAN §2.9.3; D-010, E-037; ADR 0127).
//!
//! `parser` frames bytes and reads XPression's command grammar; `exec` maps a command onto
//! D1's `PlayoutHandle` ops (framebuffer → channel, Take ID and layer ranges, the GPI rule);
//! `listener` owns the TCP acceptor and UDP socket, one task per connection, and implements
//! the settings transaction's `RossTalkOps`. Nothing is ever written back to a client.

pub mod exec;
pub mod listener;
pub mod parser;
#[cfg(test)]
mod tests;

pub use listener::{MAX_TCP_CLIENTS, RossTalkLease, RossTalkListener, bind_addrs};
