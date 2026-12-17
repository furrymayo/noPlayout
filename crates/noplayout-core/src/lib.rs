//! noPlayout engine library (`noplayout-core`). The headless `noplayout-engine` binary is a thin
//! wrapper over this crate (E-001, E-002).
//!
//! M0 scope (PLAN §7): single-instance lock, rolling logs, `GET /api/v1/health` on loopback, and
//! launching one output process plus one renderer over the control protocol to prove the process
//! model end to end. Shows, playout, settings and the OGraf APIs arrive in later milestones.

pub mod channels;
pub mod channelspec;
pub mod children;
pub mod client;
pub mod ctl;
pub mod designed;
pub mod diagnostics;
pub mod editor;
pub mod health;
pub mod hostbus;
pub mod http;
pub mod instance;
pub mod library;
pub mod logging;
#[cfg(any(test, noplayout_m5_identity))]
pub mod m5_identity;
pub mod monitor;
pub mod outputs;
pub mod paths;
pub mod playout;
pub mod preview_policy;
pub mod program;
pub mod recovery;
pub mod rosstalk;
pub mod selftest;
pub mod settings;
pub mod show;
pub mod supervisor;
#[cfg(test)]
pub(crate) mod test_ports;
pub mod testpattern;
pub mod time;
pub mod timing_profile;
pub mod token;

/// Default HTTP port (IDEA §4.2: web output port, default 8686).
pub const DEFAULT_PORT: u16 = 8686;

/// Header carrying the per-launch internal token on loopback-only routes (E-034).
pub const TOKEN_HEADER: &str = "x-noplayout-token";

/// Environment variable through which a supervising app hands the engine its internal token.
pub const ENV_UI_TOKEN: &str = "NOPLAYOUT_UI_TOKEN";

/// A fresh per-launch token. UUIDv7 carries 74 random bits; it guards loopback-only routes and
/// child control sockets against accidental cross-talk, not against a local attacker.
pub fn new_token() -> String {
    uuid::Uuid::now_v7().simple().to_string()
}

/// Unit tests that spawn child processes hold this shared; tests that need an `flock` released
/// the moment its file is dropped hold it exclusively. A child forked while the lock file is
/// open keeps a copy of its descriptor until it execs, which briefly keeps the lock held.
#[cfg(test)]
pub(crate) static FORK_GUARD: tokio::sync::RwLock<()> = tokio::sync::RwLock::const_new(());
