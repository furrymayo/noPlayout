//! Test and harness only: decodes the frame-oracle patches from received pixels and judges a
//! run against PLAN §5.5's thresholds (E-048). Reads pixels and timecodes only, never
//! noPlayout's own counters or logs.
//!
//! - [`layout`]: patch geometry, shared with `fixtures/frame-oracle`, plus a reference encoder.
//! - [`decode`]: patches from FILL/KEY planes (whole or cropped).
//! - [`analyze`]: Δn classes, tears, key mismatch, timecode steps, source period, step check,
//!   lag band, and the thresholds per mode and rate.
//! - [`dump`]: reading an output-process paint dump.
//! - [`receiver`]: the same analysis at an NDI receiver (M2 task 7, ADR 0094), plus the
//!   receiver-only checks (geometry, `FrameRate`, arrival gaps, FILL/KEY timecode equality,
//!   the alpha round trip) and a per-frame stream for S7b.
//!
//! The `noplayout-oracle` binary runs it on a dump directory (`noplayout-oracle <dump>`) or at
//! a receiver (`noplayout-oracle receive`).
// The recovery-probe patches decode with [`decode::read_probe`]; the S7a harness that uses them
// is task 8.

pub mod analyze;
pub mod decode;
pub mod dump;
pub mod layout;
pub mod receiver;

#[cfg(test)]
mod receiver_tests;
#[cfg(test)]
mod tests;
