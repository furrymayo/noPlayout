# 0182. A shared scoreboard source layer with clockBurn, in its own public repo

- **Status:** accepted 2026-12-14 (Caleb "merge 33", D-067). Was: proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-14
- **Deciders:** franky, card t_56c70035; Caleb approves the PR
- **Related:** D-066 (2), D-059, D-011, D-013, E-023, E-029, E-031, E-032, ADR 0032 (licence gate), ADR 0181 (OES facts),
  PLAN §2.8 and §7 M4.5-S2 task 0; Robin `2026-12-14-vizrt-trio-webinar-fit` P2

## Context

clockBurn (Caleb's own, private repo) already has working scoreboard input in Rust:

- `cb-clock-proto`: the `ClockProtocol` trait (`feed(bytes, now_ns, out)`, `reset`, `stats`, `last_rejected`), the
  OES framer and decoder with the checksum check (ADR 0181), `ProtocolStats` and the `Sport`, `ClockState` and
  `ClockSample` types. It depends on `serde` and `thiserror` only.
- `cb-clock-source`: one blocking I/O thread per source over serial, TCP dial, UDP (one protocol instance per sender,
  capped, idle senders reaped) and replay; a transport spec syntax (`serial:`, `tcp:`, `udp:`, `replay:`, `none`); the
  `.cbclk` v1 capture format and recorder; and an SPSC ring (`rtrb`) to clockBurn's compositor. It stamps every
  `read()`/`recv_from()` with `cb_timebase::now_ns()`, clockBurn's one process-wide monotonic clock, so a clock reading
  and a video frame's capture time compare with no conversion (clockBurn ADR-001 §4).
- Tests: the OES tests run the real captures (52,387 baseball frames, a football frame, a 120 s field-hockey `.cbclk`).

At clockBurn origin/main ab12284 that is about 1,200 lines in `cb-clock-proto/src`, 3,000 in `cb-clock-source/src`,
and about 3,200 lines of tests. noPlayout's M4.5-S2 plans the same pieces again (transports, framer, OES decoder, a
capture format). D-066 (2): Caleb approves sharing clockBurn's scoreboard source code with noPlayout under noPlayout's
licence, and S2 builds on it rather than a second port. The variable store stays in noPlayout's engine (D-059); there is
no hub service (deferred, D-066 (2), Robin's P7).

**Caleb's terms (2026-12-14, relayed by Rayleigh on this card).** He understands that the shared code becomes open
source (Apache-2.0, in a public repo) and is fine sharing it **"for now"**. So the shared boundary is the **scoreboard
source layer only**: transports, framing, decoders and capture/replay. Everything else in clockBurn (compositor, timing
alignment, video I/O, OCR, UI, config, release tooling) stays private, and the arrangement must be reversible for
future code.

Facts that shape the choice:

- **Visibility.** clockBurn is private; noPlayout is public. A public noPlayout cannot build against a private git
  dependency (CI and every outside clone would fail), so whatever noPlayout depends on must be public.
- **Toolchains.** clockBurn pins Rust 1.98.1, noPlayout 1.100.0 (E-029); both are edition 2024. The shared crates must
  build on both until clockBurn moves its pin.
- **Licence state.** clockBurn's `LICENSE.txt` is a draft placeholder that grants nothing, pending its own release
  review. Publishing the shared files under Apache-2.0 is Caleb's grant as their owner; it does not change clockBurn's
  licence for anything else.
- **Prior art.** clockBurn's OES code was written from its protocol reference, which drew facts from four earlier
  scoreboard projects. Facts carry no copyright, but any copied code would. Only Caleb's MIT `unc-virtual-score-server`
  is already cleared (D-013).
- **Dependency policy.** Both repos run `cargo deny` with `unknown-git = "deny"` and an empty git allow-list, so either
  consumer must add the shared repo's URL. noPlayout pins exact versions (`=x.y.z`) in its workspace; clockBurn uses
  caret ranges. `serialport` (MPL-2.0, file-level copyleft, used unmodified) is already allowed by both (E-031).
- **History.** clockBurn's git history holds private material (venue captures with addresses, other crates). It must
  not be published.
- **Time.** clockBurn's arrival stamps are frame-accurate only because they are taken in its own process, on its own
  clock, at the read. A network hop between clockBurn and its scoreboard input is not acceptable.

## Options considered

1. **Two copies (status quo).** noPlayout ports the OES code and transports again in S2. No coupling, but two decoders to
   keep correct, and noPlayout's would again be checked only against simulators unless the captures are copied over.
   This is what D-066 (2) rules out.
2. **(a) The crates live in noPlayout's workspace; clockBurn depends on them by git rev.**
   - For: one fewer repo; S2 workers change the decoder and the engine adapter in one PR under noPlayout's gates; no
     cross-repo version bump for noPlayout.
   - Against: clockBurn's build fetches all of noPlayout (about 107 MB of git objects today, CEF fetch tooling, the UI) to
     get two small crates; every shared-crate change runs noPlayout's full matrix, including the macOS lanes ADR 0176 had
     to ration; noPlayout's workspace lints, exact pins and MSRV 1.100.0 apply to crates clockBurn must build on 1.98.1,
     so noPlayout would need an extra 1.98.1 lane for those crates only; and the shared boundary is a set of directories
     in a larger public repo, harder to see and to stop sharing cleanly.
3. **(b) A separate public repo that both depend on by git rev. (Recommended.)**
   - For: the repo *is* the boundary Caleb set: only what is in it is public, and everything else in clockBurn stays
     private. Its CI is small and cheap (Linux, macOS and Windows; both toolchains). clockBurn fetches only the shared
     code. Each consumer moves to a new revision on purpose, after its own gates pass. Reversible: if Caleb stops
     sharing, clockBurn keeps its last revision (already Apache-2.0, so nothing is withdrawn) and carries future work
     privately in its own crates, with nothing in noPlayout's history to untangle.
   - Against: a third repo to maintain; a change that both the decoder and noPlayout's engine need is two PRs (shared
     repo, then noPlayout's rev bump); a new repo is a repo-settings action Caleb has to approve.
4. **(c) Publish the crates to crates.io.** Cleaner version ranges, but publishing is a release act for every change and
   names are public forever. Not now; option (b) can move to it later without changing either consumer's code.

## Decision (proposed)

Option (b).

- **Repo and crates.** One public repo (name for Caleb to pick; working name `scoreboardSource`), Apache-2.0 with a
  `LICENSE` and a `NOTICE` (copyright Caleb; the MIT notice of `unc-virtual-score-server` where its material is used,
  as noPlayout's `fixtures/oes/README.md` does). Two crates at first, mirroring clockBurn's split: a pure,
  hardware-free **protocol** crate (trait, framers, decoders, stats; OES now, Daktronics later per D-010) and a
  **source** crate (transports, the I/O thread, `.cbclk` capture and replay). Crate names drop the `cb-` prefix.
  Nothing else from clockBurn goes in.
- **Extraction.** The first commit copies the files at a named clockBurn revision (ab12284 or later) into a fresh
  history, never clockBurn's git history. Before it lands, a reviewer confirms that the protocol code is clockBurn's own
  or from the MIT `unc-virtual-score-server`, and contains no code copied from the other prior projects (facts only).
  clockBurn then deletes its two crates and depends on the shared ones in the same step, with its own gates green: its
  OES tests and real-capture counts unchanged.
- **Clock.** The shared source crate does not own a time base. A source is started with a clock handle
  (`fn() -> u64` or a small trait, monotonic nanoseconds); clockBurn passes `cb_timebase::now_ns`, so its stamps are
  exactly as today, taken on the I/O thread at the read, in-process. noPlayout passes its engine's monotonic clock.
  `cb-timebase` stays private.
- **Common update type.** The protocol crate's decoders emit one allocation-free, `Copy` value per frame:
  `t_arrival_ns`, `sport`, and a fixed-size, per-layout set of typed fields (every field of the layout, each with a
  value or "blank"). `ClockState` and `ClockSample` remain as they are, as a projection of that value (a
  `clock_sample()` function in the protocol crate), so clockBurn's compositor, `ClockHistory` and SPSC ring see the same
  types and no allocation on its hot path. noPlayout's `noplayout-decoder-oes` adapter maps the same value to its
  field-oriented `DecodedUpdate`s (string field ids, allocation allowed: it runs in the engine, not a frame thread).
  The trait's `feed(bytes, t_arrival_ns, out)` shape is kept.
- **Toolchain and edition.** Edition 2024. `rust-version` is the lower of the two consumers' pins (1.98.1 today); the
  shared CI runs the gates on that MSRV and on the newer pin (1.100.0). A consumer moving its pin does not force the
  other; raising the shared MSRV is a deliberate PR once both consumers are on or above it.
- **Dependencies and licences.** The shared crates declare caret ranges (they are libraries); noPlayout's `=` pins
  in its workspace must fall inside them, so `cargo deny check` and `cargo xtask licences` on noPlayout see the real
  resolved graph. The shared repo runs `cargo deny` with the **intersection** of the two allow-lists, so a dependency
  that passes there passes in both. Each consumer adds exactly the shared repo's URL to `[sources] allow-git`. Nothing
  copyleft beyond `serialport` (MPL-2.0, unmodified, E-031); none of it enters `noplayout-renderer`'s tree (E-032: the
  datasource code runs in the engine).
- **Versioning and pinning.** Both consumers pin `rev = "<full sha>"` (no branch, no floating tag). The shared repo tags
  `v0.y.z` and keeps a changelog; a breaking change bumps `y`. A consumer's bump is its own PR, with its gates green on
  the new rev; noPlayout's PR names the rev in STATUS.md.
- **Captures and fixtures.** The real OES captures move into the shared repo's fixtures under neutral names, with
  `.cbclk` headers redacted (host name, addresses) and the original MD5s recorded; the records are unchanged. The
  recorder gains the redaction step, so a capture that may be committed is always redacted (AGENTS.md: no addresses or
  host names in tracked files). clockBurn's private copies stay as they are.
- **What noPlayout still owns:** the bridge from the I/O thread into its async runtime (a bounded channel), its
  `Decoder` registry and conformance test, source states and backoff as §2.8 states them where the shared code differs,
  feed variables, links, override, hold-on-loss and all UI. Gaps the shared transports have at ab12284 (`tcp-listen`,
  UDP multicast, the accept-from filter) are added in the shared repo by S2, so clockBurn gets them too.
- **Reversibility.** Shared code is Apache-2.0 for good once published. Stopping the arrangement means clockBurn stops
  contributing new work to the shared repo and either stays on its last revision or forks it privately; noPlayout keeps
  using and maintaining the shared repo on its own. Nothing outside the source layer is ever in scope, so there is no
  later code to pull back.

If Caleb prefers option (a), the same rules apply except the crates live under noPlayout's `crates/`, clockBurn's
`allow-git` names noPlayout's URL, and noPlayout adds a 1.98.1 lane for those crates.

## Consequences

- S2 gains task 0 (extraction, two build cards with reviews: shared repo, then clockBurn's switch-over) and loses most
  of its transport and capture work; extending the decoder to every OES field is new work either way. PLAN §2.8 drops
  rev 4's `.npcap` for `.cbclk` v1.
- clockBurn's clock path is unchanged in behaviour: same thread, same stamp point, same clock, same types.
- Caleb approves: the PR (this ADR), creating the public repo (name and settings), and the first public push of the
  extracted code. The `allow-git` entries are ordinary reviewed changes in each repo.
- A future Daktronics decoder (D-010) is written once, in the shared protocol crate, for both products.
- Rollback. Before extraction: existing consumers stay pinned at their current revisions (clockBurn keeps its own
  crates; noPlayout has no OES code yet) and S2 is **paused**, pending either a revised shared mechanism (option (a),
  or another home that still gives one shared copy) in a superseding ADR, or an explicit decision by Caleb. Rejecting
  this ADR's choice of home does not reopen option 1: D-066 (2) rules out a second, independent port, and only Caleb
  can change that. After extraction: both consumers stay on their pinned revisions, and stopping the arrangement
  follows "Reversibility" above.
