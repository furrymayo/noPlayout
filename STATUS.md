# noPlayout status

**Milestone:** M4 (in progress, card t_d0d66944, branch `m4/playout`). M1 and M2 are merged (PR #2, #7). Plan approved 2026-11-26 (D-016); macOS arm64 first (D-017).

## Next (D-060, 2026-12-08; D-062, 2026-12-09)

Build order is now M5 A0 (contract freeze) → **M4.5-S1 Show variables and linked fields** → the rest of M5 → M6-Mac
(first air); M5 and M6-Mac slip by S1. S1 fixes the score and clock that only worked on air and reset at OUT → TAKE
(D-059). OES (S2), file sources (S3) and the rest of Data sources (S4) stay after first air, M3 and M3-R (D-062).
Plan of record: PLAN.md §7 "M4.5-S1" and "M4.5 (the rest)"; ADR numbers 0171–0180 are reserved for S1 (0171–0174
expected) and land with its PR.

**D-062 (2026-12-09):** after M3 comes **M3-R, a tablet remote page** (status/tally, touch TAKE/NEXT/OUT by Take ID,
Show-variable buttons, program monitor only), then S2–S4. Planned only, nothing built: PLAN.md §7 "M3-R". Franky's
size: medium-large (about 4–5 cards incl. review). Before it is built: Usopp's mockups (his questions on t_093443df,
parked until the slice is scheduled) and an ADR package with Caleb's OK on the LAN program monitor (reverses review
probe D); ADR numbers 0190–0195 reserved. Until then the touch remote is Companion's Web Buttons page with the S1
re-pointed buttons.

**D-066 (2026-12-14):** planned only, nothing built (PLAN.md §2.8, §7). OES facts corrected to clockBurn's verified
spec (checksum, frame lengths, clock-stop bit; ADR 0181); S2's gate adds clockBurn's real captures. Proposed: a shared
scoreboard source layer with clockBurn in its own public repo (ADR 0182, S2 task 0); a network variable-feed source in
S3; per-variable source switching with fallback and a "what will this item show" view with a pre-air check in S4;
Show-variable groups for the M3-R layout (ADR 0183). New milestone **M4.6 Data integration, rosters and replication**
(StatCrew XML, Sidearm, Excel, CSV; rosters, Take-ID replication, lineups, data desk); ingest needs S3, completion needs
S4. Its place is settled (D-067, "M4.6 first", chosen over "M6 first"): … → M4.5-S2 → S3 → S4 → **M4.6** → M6
Windows/Linux.
S2's M0-vector negative case: 19 checksum-valid, 14 accepted; parser counters 2,141 bad checksum / 5 unknown / 14 ok.

## M4 (in progress)

**M4.5 S1, show variables (D-059/D-060, UI rev 5 per D-061; integration t_4df387d1, branch `s1/variables`, draft
PR #21, not merged).** Shipped on the branch: show variables (Number, Text, Yes/No, Clock) in show schema v2 with
migration and refusal of newer files (ADR 0171); the remote-name variable API and events (ADR 0172); clocks on the
engine server clock with round-up countdown display, exact stop at 0, followers and restart carry-on (ADR 0173);
item fields static or linked through one effective-data builder, one shared 50 ms per-item gate, typing in a linked
field sets the variable, undoable link/unlink/hidden-action edits, delete bakes values into links, and K-path/cold
restore re-push current linked data with no journal/checkpoint/threshold change (ADR 0174); a refused link never
changes what is on air (Updates omit the key; the next TAKE or cue loads the typed value) and Health says which value
is on air; the S1 UI: Data sources → Show variables, the paged Variables panel, ⇄ linking, hidden own actions, the
Remote control Show variables table (ADR 0175); the Basketball S1 preset. Usopp's wording (4) and visual (5)
blockers are fixed on the branch, re-check pending. Review B1 adds the undoable `resetData` edit: item Reset
replaces typed defaults (including linked fallbacks) without writing show variables, links or hidden actions.

Verified locally: fmt, clippy macOS + Windows target, core/datasource tests, web check/test/build, kit python tests;
a real-engine + WebKit e2e of spec §7 rows 1–7 (`scripts/s1-e2e.sh`) passed ×3. Kit `RUN-S1-ROWS.command` (rows
1/3/4/5 on real CEF + NDI) and `RUN-S1-D038-CLOCK.command` (10-minute 1080p59.94 D-038 row with a linked Game clock
under a minute at about 10 Hz; the S1 show is opened before the oracle goes on air because show switching is refused
while anything is on air) are wiring-proven only.

Open limits: M2-mini acceptance (rows above, noComms running per D-053, judged against the M4 baseline) and the
independent cold review are owed. Not in S1 by design (UI.md §0.8): MANUAL / Back to live, data feeds, remote-name
editing and drag reorder. Cued previews get no live pushes (TAKE refreshes them). Native Windows/Linux runtime is
unproven. Formatted-clock pushes grow the on-air journal (about 3,500 Updates for a two-half game clock, under the
50,000 warning; no compaction).

**D-064 pinned-link images, engine half (ADR 0177; card t_8fc1ca06, branch `d064/pinned-links`, not merged).**
Shipped on the branch: an http(s) link in an OGraf Image field is fetched off the air path by a guarded reqwest
client (destinations checked in the resolver, loopback/link-local/multicast/reserved always refused, LAN only for a
`host:port` approved per machine in settings `media.lanImageHosts`, 5 redirect hops re-checked, no https→http, byte
and pixel caps on the stream, magic-byte types, SVG rejected on DOCTYPE/ENTITY/script/handlers/external hrefs) into
`<data>/media/<sha256>.<ext>`; the show (schema v3, `mediaPins`, v1/v2 migrate on open) records the pin outside undo;
`effective_data` substitutes `/media/<sha>.<ext>` at CUE/TAKE/update/recovery, blanks refused links with a red
warning and passes an unpinned link through with the amber one; an on-air instance never swaps (the next TAKE
does); show open verifies every copy by hash, re-fetches missing files, revalidates quietly and reports one
preflight line; `GET /api/v1/rundown/media`, `POST …/media/refresh`, `POST …/media/use-previous`, the launch-token-
only `POST /api/v1/media/lan-hosts`, `GET /media/{sha}.{ext}`, Health `playout.mediaNotSaved` and media warnings
after link warnings, all in OpenAPI with wire fixtures. Deliberate limits, each `TODO(D-064)` in the code or here:
**no garbage collection** of the media store (ADR 0177 §2.6: a later "clean unused images" action; the store grows
with operator activity, bounded by the fetch caps); **the web UI waits on Usopp's wording** (card t_47902514; every
operator-visible string sits in `playout::wording::media` marked `TODO(D-064 wording)`, no screen reads the new
routes yet); **the renderer egress policy is a follow-up ADR** (ADR 0177 §9: a URL in a non-image field or a graphic
that fetches on its own still reaches any address through CEF). Also not here: "Choose file…" into the store, export
bundles with images, video URLs. The LAN "refused until approved, then fetched" test stands a loopback server in for
a LAN host through the test-only exact-address exemption; a real LAN fetch has not been run.

Round 2 (franky's changes after Usopp's wording handoff, same branch): bytes the fetcher rejected (`notAnImage`,
`tooLarge`, `unsafeSvg`) blank the field when there is no saved copy (ADR 0177 §3.1/§5.4 amended; with a copy every
failure keeps it); `GET /api/v1/rundown/media` entries carry `category`, `copy`, `checkedAt`, `previous`,
`approvalHost`, `blanked` and `changedAtOpen` (engine memory, cleared by an explicit save or "Use previous image");
`DELETE /api/v1/media/lan-hosts/{host}` removes an approval under the same launch-token-only gate (later fetches
refused again, saved copies stay in use); `PUT /api/v1/settings` keeps the stored `media.lanImageHosts` unless the
request carries the launch token (franky review finding; a remote client can still read the list); engine placeholder
strings say "web image", never "linked image" (Usopp's §0 vocabulary; the final strings in `design/d064-wording.md`
are **not applied**, Caleb hasn't approved them); fetch log lines name `scheme://host[:port]/path` only; a
concurrency test proves 4 in flight / 2 per host; three `#[ignore]` real-network tests (public https PNG, badssl
expired and self-signed → `tls`, `localhost` / `localtest.me` / `lvh.me` → `blockedAddress`) pass with the production
fetcher on the Studio (run with `-- --ignored`).

Round 3 (Windows CI failure on PR #28): the store wrote the same content-addressed file from three fetches at once
(identical bytes behind three URLs), and on Windows `MoveFileExW` refuses to replace a destination another writer has
open for its read check, so one fetch ended `StoreFailed` (shown as `unreachable`). Fix: a failed rename counts as done
when the destination already holds the bytes, and the fetch task retries the write; the test fetcher's connect and
total timeouts are 2 s / 10 s and the concurrency test waits on conditions instead of fixed sleeps. 50× single-threaded
and 25× parallel loops on macOS: 0 failures.

**M4-I6 (`m4/integrate-2`):** I4/main, UI fixes A/B and the acceptance-kit fixes
are integrated with main's timing/harness resolutions retained. The shared keyboard/click
transport chain releases on answer, 25 ms after dispatch, or 500 ms; CLEAR ALL preempts
unsent work, and queued TAKE expiry has provisional feedback (ADR 0142). Slice A's
held-status handling remains. Removal-only Dispose reaches retained buses during a
restart, preventing OUT/deleted cues from replaying (ADR 0141); superseded held data
edits complete silently. Settings-driven multi-channel playout, RossTalk/control APIs,
the composed operator UI and both 30-step kit launchers are built. The UI schema ADR
is **0140**; **0132** remains main's pump ADR. Test rigs own port-0 sockets through
handoff, retain actual suggestion probes, and await SaveDone before sampling revisions.
Final-head gates and loaded-core repetition evidence are reported separately, not assumed.

Open limits (`TODO(M4)`): freeze-on-OUT diagnosis awaits a later decision. **First-load
renderer stall (D-057, known issue at merge):** on the 8 GB M2 a graphic's first load into
the on-air renderer can block painting for > 250 ms; K2g recovery restores the picture
(Lineups on Main 2/2 with previews on; the Timeout cue on Video Board once with previews off;
0 in the final m1-502 pair). Output pacing was unaffected. Next: diagnostics-only follow-up
t_68d562d2 (per-load timing, renderer tasks > 50 ms), 3 API repeats, then Caleb chooses B/C/D;
no threshold change. Downgrading
below **6bb4918** after a format change drops crash-restore; keep the journal. Core lib
tests hold every reserved port through handoff (`test_ports`, t_c6a3d84f); a free-port gap
remains only in the cross-process integration tests `tests/token_persistence.rs` (a real
engine process reads the port from `settings.json`) and the ignored real-CEF
`tests/settings_startup.rs`. Loaded proof (core lib binary, 2 lanes × 10 per series, shared Mac):
0 port-class failures in 60 branch runs (20 of them with 4 extra CPU burners) and 20 main runs.
The three non-port flake classes (card t_d7a50e5a) are fixed in test code only, with no product
timing change: `channels::process_tests` spawns symlink one pre-warmed fake-child wrapper, so the
macOS first-exec assessment of freshly written scripts no longer runs inside the 5 s/10 s
launch deadlines (option E, Caleb 2026-12-14); the events `lagged_socket` test samples revisions
with autosave quiet (autosave's own un-awaited start-up and 1 s debounce writes bumped the rev);
the diagnostics bundle test plants a non-hex secret (the random 32-hex `health.engine.epoch` held
`"abc5"` about once in 2,260 runs). Loaded proof on the combined branch (commit 48fac50, core lib
binary, 2 lanes × 10 full runs = 20 runs per series, shared 16-CPU Mac): **20/20 clean, 0 failures**
with 8 CPU burners on ambient load (1-min load up to 79, median 66), and 20/20 clean at low ambient
load (3.6–44). A third series with 16 burners peaked at load 169 (~10× oversubscribed): 18/20, its
6 failures all a separate wall-clock class (links 10 Hz clock cadence, the 10 s engine handle
timeout on 5,000-item edits), none in the fixed classes; triage card t_5bb39226.
**Known load limit of the debug core lib suite (t_5bb39226, Caleb 2026-12-14: out of scope):** four
wall-clock tests (links `shared_gate_bounds…`, api `basketball…fifty_ms_gate`, review2 size caps,
shows refused-last-show) are validated clean up to 1-min load ~120 on the 16-CPU Studio and known to
fail intermittently at ≥140 (~10× oversubscribed). An uninstrumented re-run at in-run load
22.7–179 was 40/40 clean (t_a0b90691). The 10 s handle deadline stays as it is. The two links
cadence tests no longer use the wall-time ±20% floor (approved option i, t_8315cffb). They check
that no Update after a passed clock boundary went out without the clock (zero is terminal), which
a merely late actor passes and which catches a re-arm-per-press clock starvation the old floor
missed, plus a 10-key liveness floor. The 50 ms gate cadence itself is pinned in paused Tokio time
(`shared_gate_sends_every_fifty_ms_of_actor_time`, t_b53d7229), where host load can't move it.
The five-second configure-timeout test now uses D-068's evidence-gated single fresh-rig re-run
(D-024 extended): only Lost with a ≥400 ms first-output Ping-receipt gap is inconclusive;
Lost without that evidence and two consecutive inconclusive attempts still fail. Its timeout
and serialization assertions, product code and timing constants are unchanged.
`TODO(M4)`: the import picker is still wry's app-modal panel (card t_f7999da5); the bounded post-picker import does not fix a native-picker freeze (ADR 0170).
Mini acceptance: both 30-step shows (keyboard and API, two-channel NDI, noComms running)
**PASS on kit m1-502 = 74dd4a9** (table below); Caleb/Usopp picture/privacy review of the
keyboard checkpoint PNGs and NDI pictures is still owed. The historical persistent api-5 C1
mismatch remains unattributed. A pre-merge Codex delta review of the final head is run by
Rayleigh before merge.

**Pre-merge fixes (t_2df60827, after review t_5862947a; supersede m1-502 for the keyboard
run):** (R1) a held key is one press: auto-repeats of keys the layer owns are consumed, so a
held Space/Enter no longer also clicks the focused button natively, and Shift+Enter clicks
once per press (ADR 0130 held-keys amendment; real Chromium + WebKit test
`web/browser-tests/held-keys.mjs`, 12/26 failing before, 26/26 after). (R2) the gate's
early cross-site exception admits only the exact packaged origin (`tauri://localhost` on
macOS/Linux, `http://tauri.localhost` on Windows), no other port or alias; the dev origin
is never admitted cross-site (ADR 0125 §8, 0136 §5). (R3) the kit's NDI check ages a frame
at the check: `ageMs` + time since the watcher wrote, same 1 s bar; a stopped or hung
watcher fails. RUN-SHOW-KEYS must be re-run on the new kit; see the kit card for API.

**Preview monitors off by default on every computer (D-058, extends D-056):** automatic
(`ui.previewMonitors: null`) now resolves to off whatever the RAM; Settings → General still
turns previews on, and that choice persists. Reason: the standby's preview browser starves the
on-air renderer on 16 GB / 4-core machines too (Windows CI, same code: 0 FAIL with previews off
vs 8 and 11 at the old default; t_02fe66b6). RAM is still read at startup, and
`preview_policy::preview_default` is the one place to restore D-056's > 8 GB rule.
`TODO(M4)` follow-up: D-056 option A (pause the preview renderer while hidden, cap it near
10 fps when shown) is what restores previews by default. The 8 GB show Mac is unchanged (it was
already off); no timing or threshold change.

Scope: PLAN §7 M4 exactly (D-031: NDI only; no M3/M4.5 work). UI to UI.md rev 4 (D-035) with the game-clock
controls of D-032 (on-air strip actions and the Take-ID action route). Work packages merge into `m4/playout`:
settings store (`m4/a-settings`), show/rundown model with Take IDs (`m4/b-show`), multi-channel engine
(`m4/c0-channels`), then playout, APIs, RossTalk, UI, show script and the mini acceptance runs. Shared ids and
types: ADR 0108 (`channelspec::ChannelSpec`, channel ids `"1"`–`"4"`). Build tier: Codex gpt-6.1-sol for the
work packages (Anthropic week ≥ 80 %, Caleb's 2026-11-11 rule), frontier design and review.

**I1 integration (t_613c05f1, `m4/integrate-1`; pending parent frontier review):** A `2e7182a`, B `70d9fe1`,
C0 `1bebe53`, and main through `4059148` are merge-committed, in that order. All foreground
gates passed after each merge. M4 ADRs renumbered to **0115–0120**; every old-number reference
in docs/crates/STATUS/PLAN removed. PR #13 is deliberately not merged.

`ManagerChannelOps` (ADR 0121) supplies the snapshot mirror, actual-set refresh after failed
operations, synchronous on-air watch, and idempotent transaction holds. A held remove keeps
graphics for undo/cold replay; release retires a removed channel's journal. The real settings
actor/EngineResources test adds channel 2 and refuses an unconfirmed on-air restart with 428.
The exact M2 harness environment-name list and parser-read coverage test are present.

Ordinary engine launches now open the settings store in the data directory, including defaults,
last-good/rejected recovery and newer-version hold. Channels and the public listener come from
that document; `--port` is a harness-only override. A stable process-lifetime loopback-only
internal listener serves renderer URLs/host routes, independent of public listener rebinds.
The settings API is mounted; health adds live settings recovery/status, without the document.

Any listed parser input selects harness mode (even if empty): the original CLI-port listener,
environment channel specs and child launch profile stay in place. Settings recovery still
opens for other sections; channel/server edits return 409 before persistence/resources change,
and Reapply cannot replace environment channels. Status includes `harnessMode`. A disabled-only
RossTalk placeholder refuses enabling it with "RossTalk is not available in this build".

The real-process settings test was run: two channels/six healthy children from the saved file,
public rebind with old port closed, unchanged child PIDs, then successful pattern load/play and
two channel-2 monitor JPEGs. The inherited real harness smoke also passed, including Reapply
preserving all six child PIDs. These are local functional checks, not timing/mini acceptance.

**F1 fixes (round-1 review, settings/HTTP/channels):** a failed output restore no longer retires
a live channel: a reconfigure during an output back-off is refused as "restarting" and a live
output that nacks the restore (no NDI runtime) keeps the channel on its old spec; typed
configure outcomes replace message matching (ADR 0120 §5–6). A committed held removal journals
its disposes. Faults, superseded-incarnation kills and `NdiCheckAgain` go straight to the
channel's supervisor instead of queuing behind lifecycle steps (ADR 0119 §1). `ChannelOpError`
carries a `kind`; refusals log at info; not-running errors say `Channel {id}`; a rename-only
reconfigure keeps NDI stats. Settings startup never moves or overwrites the operator's file for
a resource failure and keeps going when `rejected/` cannot be written (ADR 0116); Reapply with
nothing to do keeps the revision; a slot swap plans adds before removes; removing an on-air
channel needs the 428 confirmation (wording pending Usopp); `--port` alone selects harness mode
(ADR 0121 §6/§8); the public gate accepts the launch token from loopback so the app and monitor
WebSocket work with an access token set (ADR 0115); "This computer only" survives a host without
IPv6. Left for later: R3-3 (PR #13 reconciliation), R3-4 (mini S7a), R3-8/9, R1-8, R1-11.

**F1 fixes (show model, R2):** `Change` compares items by id and reports `removed_items` and
`order_changed`. Undo snapshots are structurally shared (`Show.items` holds `Arc<RundownItem>`,
JSON unchanged): an edit copies only the items it touches, and the journal charges each snapshot
what it newly owns against a 16 MiB budget beside depth 200 (ADR 0118 §2). On a realistic
300-item show, 200 single-field edits cost ≈ 3 MB resident (was ≈ 1.3 GB); whole-show renumbers
keep about 27 entries. `peek_undo/redo` and `preview_undo/redo` let playout refuse an undo that
would remove an on-air item. Model input/output types carry camelCase serde (ADR 0117 §9; `Edit`
tagged by `op`); `ShowError` serializes with kind, UI.md message and options. Batch edits report
the caller's `items[i]` path. Settings store `show::AssignmentRule` (same wire names).

**D1 (show service + playout engine, `m4/d1-playout`; ADRs 0122, 0123):** one `Playout` actor
owns the open show, its files and the per-channel playout state; `PlayoutHandle` is the only
API for show edits and playout ops, every method answering `PlayoutError { kind, message }`
in UI.md words. Shows live in `shows/<uuid>.show.json` (atomic write through the settings fs
layer; autosave 1 s after the last edit, retried every 5 s on failure with Health `playout.autosave`
failing; flushed on switch and shutdown; caps 16 MiB / 5,000 items / 200 groups / 256 KiB per
item's data) with `app-state.json` naming the last show; a refused file opens "Untitled show"
and is reported, never touched. The on-air journal moved from `shows/dev.onair.jsonl` to
`shows/<show-uuid>.onair.jsonl` (`HostBus::set_onair_log`); each load records its rundown item,
so the cold-start restore offer names "10 Scorebug" and its step; accept seeds the channel
actors and every registered page rebuilds from a fresh `Snapshot`, decline appends disposes.
Cue preloads (one per channel), TAKE (Update before Play when data changed, cut replace), TAKE &
ADVANCE, NEXT STEP (refused at the last step), OUT (dispose on the stop's result or after 5 s),
CLEAR LAYER / ALL (999 left alone), the Take ID routes incl. D-032 (b) actions with schema
validation (refusals not journalled), live update debounced 150 ms, pending changes with
update/discard, the undo guard, OGraf Server API instance ops, a `LayersView` watch from the
bus (per committed change) feeding tally and a `rev`-ordered event stream whose lagging
subscribers get a snapshot. Tests: real bus actors with a fake page, real files with
`FaultFs` faults, a 10-step smoke on the Basketball fixture. Round-2 review (17 findings) fixed
on the branch with one test each (ADR 0122/0123 amendments): caps at the edit boundary,
pending ends with the instance, Health follows the mirror, one preload per item, no autosave
spin, write tokens and a waiting flush, restore / CLEAR ALL attempt every channel, journal
writer joined at exit, size checked before read, stale journal records ended on a later open,
`expect` on instance ops. **Not here:** HTTP/RossTalk/UI
on top of `PlayoutHandle` (`TODO(M4-E)` in the engine binary), the channel's configured layer
count as an item-target bound (E), the measured replay rate behind the 50,000-entry Health
warning (`TODO(M6)`), and anything on the mini.

**D2 (preview browser, §2.14 CEF-page tests, Health recovery data; ADR 0124):** the standby
renderer hosts the channel's preview browser (`/out/<ch>/preview`, a token-less mirror page that
draws the cue slot alone over black, D-007) at 30 fps on CEF's own timer; its paints become
480×270 JPEGs on the monitor socket under credits, at most one per 66 ms. The engine opens it once
the standby's program page is `Synced`, sends `ClosePreview` before `Role{active}` at a promotion,
and the preview monitor client gets state frames (`restarting` / `ok` / `unavailable`) for UI.md
§2.9 "Preview restarting…". In role `preview` the page plays the cued item locally with
`skipAnimation` so the monitor shows it as it will look on air, reporting none of that copy's
results. Protocol 6 (a mixed install fails at `Hello`). Health
`channels[].recovery` carries the standby state and eligibility, each instance's journal length
and the lag of the three CEF pages. `cef_authority_*` (five `#[ignore]` tests, real CEF) pass on
the dev Mac after `cargo xtask web` (the engine serves the pages from `web/dist/host`, which
`cargo xtask bundle` does not rebuild; the harness refuses a dist older than `web/host`, since a
page `Register` carries no protocol number and a stale host runs silently); budget numbers (release: +120 MB RSS, ≈ +4.5 % of a core with an animating cued
graphic) are in ADR 0124 §7, to be judged on the mini (R14/R20). The timing path
is untouched (no hunk in `noplayout-frames`, `cef_host.rs` or the output's per-frame code).

**R (RossTalk-compatible listener, `m4/r-rosstalk`; ADR 0127):** `noplayout_core::rosstalk`
replaces the disabled-only placeholder of ADR 0121 §10. Framing per connection (CRLF/LF/CR, CRLF
one terminator even split across segments, 4 KiB line cap reported once and resynced, nothing
executed without a terminator, ASCII only); case-sensitive uppercase verbs, `NOOP`/`noop` silent,
`CRLA` accepted as `CLRA` (Companion 3.0–3.3) and logged once per connection; base-10 numbers with
padding and negative layers; framebuffer n → channel n+1 in one function (Carbonite's base still
needs a capture). Command map onto D1's `PlayoutHandle`: `CUE`/`TAKE` with the channel:layer
override (D1 gained `takeid_cue_at`/`takeid_take_at` with a partial override, `cue_selected`,
`select_adjacent` for `UP`/`DOWN`, `out_layer`), `SEQI`, `SEQO`, `READ`, `NEXT`, `FOCUS`/`UPNEXT`,
`CLFB`, `LAYEROFF` ranges, `CLRA`; `GPI n` = TAKE n (`:0` ignored; one function for a future table);
`UNCUE*` logged as not supported; everything else unknown, logged rate-limited (first 5, then one
summary a minute per connection), never fatal, nothing ever written back. TCP and UDP on one port,
bound where the HTTP access scope binds (127.0.0.1 and ::1 for "This computer only", all IPv4
interfaces otherwise, LAN peers checked per connection/datagram), 16 TCP clients (the 17th accepted and
closed), reconnect and cap-refusal churn logged once a minute per peer IP (table capped at 1024 peers);
the acceptor owns its connections, so disable, port change, scope tightening and shutdown close every
client; a command that ran from a non-loopback peer is logged at info (§2.12). `RossTalkOps` with the settings transaction's
acquire/hold/undo/commit shape: the new port is bound before the old one closes, a port in use fails
the apply with "Port N is in use by another program." and the old listener keeps running;
`Step::RossTalk` now carries the scope so a scope-only change re-applies an enabled listener; a
failed runtime enable leaves Health on the still-running configuration (`failed` is the startup
fallback's and the double-failure's), and a same-port family switch that loses both binds reports the
listener disabled so the next apply re-plans. Review R-R (round 2) findings 1, 2, 4–8 fixed.
Health gains `rosstalk {enabled, port, state off|listening|failed, reason?, tcpClients,
lastCommandAt?, unknownCount}`. Tests: the fixture table from Robin's file (A/B/D hard, C
provisional, E behaviour), framing edge cases, the command map and a byte-exact Companion
transcript over real sockets against D1's rig, UDP, the client cap, settings enable / port change /
port in use / failed-commit undo / scope change over `FaultFs`. Smoke on the Studio shell: the real
engine (this tree's output process and renderer bundle, no NDI runtime) enabled RossTalk on 7788 through
`PUT /api/v1/settings`, `printf 'TAKE 12:0:2\r\n' | nc 127.0.0.1 7788` returned nothing and the log
read "RossTalk TAKE refused: No item 12 in this show" with Health `rosstalk.lastCommandAt` set. **Not here:** Carbonite bytes
(section C stays provisional), `UNCUE`, a configurable GPI table, the UI's Remote control switch
and Health presentation (later packages), and anything on the mini.

**E (control APIs, `m4/e-api`; ADRs 0125, 0126, ADR 0115 amendment):** `/api/v1` over
`PlayoutHandle` with one RFC 7807 problem model and one `kind` → status table (Held + `Retry-After:
1`, 202 while a renderer restarts): rundown ops, one `Edit` route, undo/redo, the Take ID routes
incl. `POST /takeid/{n}/action/{actionId}` (D-032 b, UI.md §2.10 texts), library (stable graphic-id
`index.json`, import streamed to a temp file, delete 409 while in use), shows (open/save/save-as/
rename/new/list), restore, health (`settings` status + `listener`), diagnostics (one redaction
function; R1-11). `/ograf/v1` per ADR 0026 with a conformance test over the committed
`server-api.json` (YAML hash guard, router walk, live-response schema validation against the
vendored schemas). `/ws/events` with `?since` snapshot, tally by Take ID, health and settings
frames. OpenAPI by construction (`/api/docs`, `/api/openapi.json`) with a completeness test. R1-8:
a LAN peer reads `accessToken: {set}`. A public port held at startup no longer stops the engine:
Health says `listener: failed` with a suggested free port and the app reaches Settings through the
private origin, which now serves the user routes behind the access token. Merged D1's review
round (`m4/integrate-1`): the OGraf instance ops and `clear` pass the `graphicInstanceId` +
generation the route saw as the expected occupancy (a re-take in between is 404, nothing sent);
`POST /rundown/clear-all` and `POST /restore` answer `failed: [{channel, note}]`; discard on an
off-air item is 409. Review R-E (13 findings) fixed on the branch, one test each: cross-origin
POSTs and foreign `Host`s refused at the gate (app origins, own origins and the launch-token
app relay admitted; graphics in CEF cannot reach the user routes; ADR 0125 §8), `PATCH …/data`
atomic (one Change, one undo entry, one live update), uploads staged under the library root with
an RAII guard, `GET /settings` status redacted, the library index in memory with the graphic id
persisted beside each version (`.graphic-id`; manifest id is the identity, ADR 0126 §5), late
request bodies drained (no resets), `/ws/events` floor/400/32-socket cap, clear-layer bounded,
`::1` probed by the port suggestion, private policy starting with a random token. **Not here:**
the UI, the Take ID conflict options across `PlayoutError` (UI round),
anything on the mini or with real CEF pages; the Tauri webview's exact `Origin` values are to be
confirmed by package F before the UI round. Merged with R on `m4/integrate-1`: the RossTalk
listener shares the API's playout slot (one `OnceLock<PlayoutHandle>` in the engine binary).

**PR #12 CI fixes (`m4/fix-ci-1`):** `conformance/weather` failed only in the preview page: an
on-air slot there was `display: none`, so lottie's SVG text measured a 0×0 box and set a NaN
transform (a console error, a misrender). The preview now hides on-air instances with
`visibility: hidden; opacity: 0` (layout kept, nothing painted; ADR 0124 amendment); vitest
asserts it and the weather case passes on this Mac. The Windows unit flake (`list_shows()`
without a just-saved show) was a real race: "new show" / "save as" answered before the file
write had landed; the actor now waits for that write before replying, and a gated-fs test
holds the fsync so an early answer fails on every platform. Fake-child log reads in the
channel tests wait on a bounded barrier (Linux preview-test flake).

**M4-I2:** merged main through `f3d7a81` (including PR #13). ADR 0138 reconciles the
fallible harness format parser, SIZE harness detection, central child timing profile and
spec-owned child rate/geometry. Timing policy, guard and lead remain exactly main's; settings
format validation is unchanged. Local functional tests do not replace the mini acceptance runs.

**U0-engine (UI round, Rust half; `m4/u0-engine`; ADRs 0136, 0137; D-054):** the engine gaps the UI
needs (ui-plan §1.9). API: a Take ID conflict's `{number, holderItemId, holderName, nextFree?,
options[]}` ride in the 409 body through `PlayoutError.extra`; `{"by":"layer"}` for OUT / NEXT STEP on
any occupant (API instances too); the `show` event carries the edited items, the order and groups when
the shape changed, the Take ID keys when they changed, and the show; `POST /rundown/renumber/preview`;
G7 (ADR 0117 §5 amended): past 9999 a new Take ID wraps to the lowest free number; `message` after a
paste/import remap; `GET /settings` `status.paths` (loopback as is, LAN `~`), `status.runningNow[]`
and `outcome` on every settings 503; `ShowSummary.modifiedUtcMs`. Health: `recovery` counters,
`lastFailover` / `lastRecovered`, `restoring`, `cantDraw`, structured `copyOnAir` / `copyInStandby`,
`standby.inexact[]`, `output.lastRestart`, `memoryMb` per child (`sysinfo`, once a second), `remote`
counters and a 50-line `events` ring; tested from the fake-renderer rig (warm, then cold through the
loop guard). Gate: CORS for the app origins and `NOPLAYOUT_DEV_ORIGIN` next to the origin rule, one
allow-list. **Launch token is persistent (D-054 a):** `<data>/engine.token`, created once (0600), reused
on every start, rotated only by `POST /api/v1/token/rotate`; `NOPLAYOUT_UI_TOKEN` stays a harness
override. **Removing an on-air channel no longer asks (D-054 b);** a format/mode restart still returns
428. App: the engine is spawned without `--port` and found through `engine.holder`; exit code 3
attaches; `engine_status` keeps
`token` in webview IPC and adds `dataDir` / `tokenPath` (common-ui item 4 correction);
`lan_addresses`, `open_external`, `reveal_path`, `copy_text`, `open_window`; CSP `http://127.0.0.1:*`.
Deliberate limits: `TODO(M6)` Backups list/restore (Storage shows the last-good time only, GAP-E8);
`TODO(M6)` Health render time (`Pong` carries no paint timing) and `recovery.instances[].checkpoint`
(the host bus keeps no discard/overdue state); `TODO(M5)` the program monitor's ⋯ menu (background
views, PNG still; GAP-M1/M2). The existing M2 UI's monitor tile keeps reading `engine_status.token`.
`cargo deny check` reports RUSTSEC-2026-0649/0650 (serde_json 1.0.154, a pinned dependency; the bump is a
separate PR). Events v2 adds a process `epoch` on Health and every event frame, full revisioned
`channels` updates (the snapshot's channel-ID-keyed object, not an array; ADR 0137 contract note),
and a heartbeat after five seconds without an outbound frame. Live socket and fake-page tests
cover renderer Result commits, OUT disposal, OGraf loads, cue cleanup, restore and channel life.
Native check: `cargo xtask run` on a clean profile used settings (not harness mode); killing only
the app left the engine running; relaunch kept its PID, show, on-air/cued state and token, and the
monitor upgraded with 101. This was an empty-show shell/attachment probe, not a visual or timing
acceptance: the first probe saw renderer readiness change during headless K3a recovery; the repeat
passed the attachment assertions. Real UI pixels, OS bridge interactions and live-show reattach
still need human acceptance. The optional app Windows cross-check could not run its resource
build (`llvm-rc` missing on the Mac); the required core Windows clippy check passes.

**U0-web (UI foundation, `m4/u0-web`; ADRs 0128–0131):** the front-end contracts the three screen
packages build on: `web/ui/lib/types.ts` (every wire shape from E's code, the §1.9 gap fields as
optionals the UI shows nothing for until U0-engine ships them), `routes.ts` (the only place paths
are spelled, guarded by a committed copy of `/api/openapi.json` that a Rust test keeps fresh and a
vitest test checks; GAP-E4's route waits in `PENDING_ROUTES`), `api.ts` (one `call()`: launch /
access token, `If-Match`, 202 as `accepted`, problems → `ApiError` by `kind`: held retried once,
busy → the restore-prompt hook, Take ID 404, field paths), `store.svelte.ts` (Svelte 5 slices,
frames applied in revision order, older revs dropped, coalesced refetches until GAP-E3),
`events.ts` (events-v2 reconnecting `/ws/events` client: server heartbeat, 15 s silence, `?since`,
upgrade readiness rather than GET-health probes),
`hotkeys.ts` (chords in ADR 0115 order, the `KeyContext` gate, fixed Take ID rows, G1 (a) numpad
table off by default), `tokens.css` from the locked tokens with bundled Inter and JetBrains Mono
(OFL, NOTICE), the shell (hash routes, top bar with show menu / lights / engine states / ⚙ /
clock, banners for degraded / newer / rejected, migrated toast, dialog and toast queues) and
wording files with a snapshot for Usopp's card. Tests: vitest cases incl. happy-dom mounts of
the top bar and the banners (happy-dom 21.0.4 is the round's one new devDependency). **Not here:**
the screens (U1–U3 replace the route stubs; today's Health panel stays reachable), the engine
and app gaps (U0-engine: ADRs 0136, 0137; the persistent `engine.token` and `POST
/api/v1/token/rotate` of D-054 are typed and pending here), the dev-origin browser loop until
GAP-E10 merges. D-054 also reversed G9: no confirm on removing an on-air channel, and no key
path (TAKE / OUT / CLEAR) opens a dialog (`web/ui/shell/keys.test.ts`).
`TODO(M5)`: the ⋯ menu on the program monitor (background views, PNG still; GAP-M1/M2).

**U2 (monitors, strip and data panel, `m4/u2-monitors-strip-data`; ADRs 0133, 0140):**
channel-following tabs, a visible Preview/Program pair with recovery overlays and hidden-socket
cleanup, per-layer chips/OUT, pinned actions and payload forms, standby hover/per-timer notes,
failover/recovered toasts and the 60 s output-restart line. The schema data panel supplies
cued/on-air/frozen titles, Live updates, pending Update/Discard, actions/pins, defaults reset
and missing-graphic state. Takeover tests found and fixed a focused-field update loop, stale
queued edits, action-form target changes, pending-send ordering and monitor retirement races.
Vitest model and mount tests cover those boundaries; isolated browser fixtures exercise the
Basketball manifest and recovery states. U0's events-v2/epoch changes are merged; local editor
and monitor lifetimes follow its generation. **Not verified live:** U1 still owns the enclosing
Playout grid (the route here is its stub); U0-engine's layer selector/Health additions and dev
CORS are not merged here. Real cue/take/live score/pinned action/renderer-kill, Tauri focus,
NDI receiver and Usopp's image-by-image visual acceptance remain integration checks. Desktop
capture failed without a display; fixture screenshots are not live-engine evidence.
`TODO(M6)`: form constructs outside the documented one-level GDD subset remain read-only.

**U0-web cross-vendor fixes (2026-12-07):** real-handler wire literals now type-check beside
route/OpenAPI freshness guards (sample coverage, not a full schema proof). Dev credentials stay
in memory and query tokens/legacy storage are scrubbed. Events-v2 epoch resets, independent
slice revisions, fetched-document revisions and persistent refetch retries cover reconnect and
HTTP/event races; channels frames carry eventual renderer state, heartbeat silence is 15 s,
and readiness comes from the event upgrade/state, not GET health. Dialog focus is acquired,
trapped and restored; consumed Esc does one action; Ctrl+Enter sends pending changes while
text is focused in Playout but is blocked by dialogs. Reapply/replace-newer preserve committed
save warnings; rejected banners distinguish defaults; shell count/aria words are centralized;
output hover rows have individual state lights. Engine-v2 integration, native focus/layout,
CEF/NDI and supported-Node validation remain separate evidence; no timing-path changes.

**U1 (Playout rundown/transport, `m4/u1-rundown-transport`; ADRs 0129–0131, U1 addenda):**
the Playout grid exposes U2 snippets; rundown groups/rows, tags, steps, channel/missing marks,
menus, server-confirmed reorder/duplicate/delete/rename/Take ID edits, conflict alternatives,
Target/Renumber dialogs, library search/import, empty show, transport and Take ID zone, show
shortcut resolution and retryable restore prompt are built. Table and mounted tests cover
entry rules, enablement, duplicate-ID alternatives, multipart import refusal, collapsed-group
following, channels-event rendering, process resets, stale work, modal focus and one-action
Esc/Ctrl+Enter. No TAKE/OUT/CLEAR confirmations. Browser fixture PNGs and geometry are retained
outside the repo for parent review (not CEF/NDI evidence); 1920px anatomy matches token sizes,
1280px wraps readout/cuts without horizontal overflow. Native `cargo xtask run` launched from
an isolated data directory but internal-request refusals prevented live UI acceptance.
Renumber preview, GAP-E1 conflict options, GAP-E2 layer selectors and GAP-E3/E6 event/remap
content are integrated and exercised by wire/mount tests (M4-I3), not pending UI routes.
UI fix slice B retains channel pins across document replacement; cue acknowledgement queues
TAKE, with a two-second tally upgrade bound; cue-driven group expansion is view-only and
unrelated frames do not scroll the rundown. Data edits flush to their original item on
selection loss/blur/unmount; TAKE waits up to 300 ms, then trusts the operator with an unsent
warning. Row objects are memoized per item and row-relevant tally/on-air facts. Remaining:
real Basketball/EBU UI import, the 30-step native keyboard and crash/restore runs, native
appearance, NDI output and Usopp's visual review. U1 does not close M4. No dependencies or
timing-path changes.

**U3 (Output Setup, Settings, Health; `m4/u3-setup-settings-health`; ADR 0134):** the four-step
NDI-only wizard, seven Settings sections with one immutable draft/If-Match Apply, inline errors,
all apply outcome rows, stale reload/keep and on-air restart confirmation are built. D-054
removal has no dialog; access-key rotation confirms and shows its result once, never in logs,
toasts or browser storage. Health has NDI status/Off rows, optional metrics, recovery copies,
CEF page lag, Remote/RossTalk, newest-first last-50 events and local counter baselines.
U0-web's events v2, epoch/slice floors and focus/Esc fixes are merged; old-process drafts and
counter baselines are invalidated. Mounted tests cover the apply bar/outcomes, cards/runtime,
no-confirm removal, rotation, stale edits, hotkeys, epoch changes and test-pattern races.
The app builds/launches but this headless session cannot capture a display; screenshots use
explicit development fixtures, not engine or NDI evidence. U0-engine/app gaps (rotation live,
CORS, persistent-token refresh, port discovery, paths/window/link commands, optional Health
fields), Basketball import through the real UI, native keyboard behaviour and Usopp's visual
approval remain unverified. `TODO(M6)`: calibrated cold-replay time is not on the wire; Health
shows journal counts, not an invented measured time. Backups/Restore remains deferred to M6.

Remaining: the UI integration and the mini acceptance runs. I1 does not complete M4.

**M4-I3 (`m4/integrate-2`; ADR 0139):** merged U0-engine, U0-web, U1, U2, U3 and F
in that order, retaining every package's work. The app composes the real panels;
tabs/grid share channel state and Ctrl+Enter uses the data panel's shell hook.
Cold manifest reads are pure and loads reject obsolete engine/request identities.
Renumber preview and token rotation are served routes, not pending; real-handler
wire literals include a non-empty channels frame and populated renumber preview.
Wire freshness waits for real save completion instead of racing startup/rename,
without normalizing away revisions or autosave. The show probe waits for successive
fresh frames matching the expected state and keeps frame traces, not an added sleep
or relaxed threshold. Forty C1 repetitions did not reproduce the historical api-5
persistent mismatch; short state-before-picture races were observed and converged.
The historical failure remains unattributed, not a demonstrated product fix. Final
integrated-head gate results accompany the handoff; native UI/keyboard, mini NDI,
reference timing and Usopp visual acceptance are still owed. No timing-path,
harness parser/environment-list, launch-profile or dependency changes.

**F (Basketball acceptance kit, `m4/f-acceptance-kit`; ADR 0135):** strict-v1 API-exported
30-step show with fixed Take IDs, six unchanged Basketball fixture packages, diagnostic measured
calibration and hash refusal, baseline-relative program-pixel oracle with checkpoint-specific
occlusion exclusion, C3 homeColor negative control/restore and C4 lower-third change. Both Finder
launchers carry kept/redacted logs, use an isolated settings-driven app/profile and discover the
persistent engine key and holder port (parallel ADR 0136, not merged here). Keyboard operations
are one System Events key per call, read-only focus traversal, no API transport fallback; they
add cropped checkpoint PNGs and app/engine process-tree RSS/CPU. `xtask kit` packages the
scripts/fixtures/operator sheet and refuses missing/escaping static dependency paths. Standard
numpad mode stays off; no confirmation is introduced for TAKE or clears. Keep noComms running.

Local real-engine program-monitor runs before the R3 tightening passed C1–C8 twice consecutively with pixels enabled:
both repeat-empty baselines 1.0, C3 original/negative/restored 1.0/0.0/1.0; no covered-region
exceptions at the scheduled checkpoints (absent matchup is deliberately API-only). These are
development functional checks without NDI, not the M4 acceptance gate. One earlier unchanged-code
attempt had C1 API state remove the matchup while the monitor stayed full-frame; that FAIL and
redacted engine log are retained for integration review (root cause unestablished), followed by
two green real runs without threshold or engine changes. Native button traversal
(Option+Tab/Shift+Enter), screenshots and both mini NDI runs are unverified; integrate the sibling
UI and ADR 0136 first. C3's temporary color PATCH/restore is oracle instrumentation in both modes,
not one of the keyboard operator's 30 steps (the unchanged schema hides homeColor).

R3 review tightening (2026-12-07): token files are never retained, even on failed discovery;
both channels check wrong-channel leakage, including Main at step 26. Matchup samples at
steps 18/19 prove drawn/changed. Two captures ≥0.5 s apart must agree ≥95% before judging;
failed pixel deadlines keep FAIL plus a +5 s `recoveredAfter5s` diagnostic. Recalibration keeps
the graphic boxes, grows homeColor to 150 px² (positive/negative/restored in the updated
functional development run: 0.58/0.0867/0.58), and pins measured action thresholds >2.2%
scorebug and >0.4% ticker. Exclusive regions <200 px² explicitly become n/a. Six package
hashes are now checked before launch; hidden Finder metadata never enters import ZIPs.
Progress is streamed/flushed with a 1200 s budget, permission errors distinguish Automation,
Accessibility and lost focus, and owned sessions clean up on Ctrl-C. Window evidence checks
Screen Recording preflight, owned ID/bounds and PNG size; native capture is still unverified.
The stdlib R3 regressions are beside `test_show_kit.py`; no new dependencies or engine changes.

| M4 reference-mini evidence | Status | Required record |
|---|---|---|
| 30-step keyboard show, 2 × 1080p59.94, NDI, noComms running | **PASS** (kit m1-502 = 74dd4a9, 2026-12-08 02:41Z): 30/30, C1–C8, NDI on both channels, 0 K2g | `docs/spikes/results/m4-show-20261208/m1-502-show-keys-20261208T024141Z/`: eight checkpoint states/pixels, window PNGs, RSS/CPU, redacted logs with the app UI key trace; `evidence.md` |
| Same 30-step API show, 2 × 1080p59.94, NDI, noComms running | **PASS** (kit m1-502 = 74dd4a9, 2026-12-08 02:44Z): 30/30, C1–C8, NDI on both channels, 0 K2g | `docs/spikes/results/m4-show-20261208/m1-502-show-api-20261208T024437Z/`: eight checkpoint states/pixels, kit NDI watch status, redacted logs |
| Human UI and picture/privacy review | TODO(M4): not reviewed | Caleb/Usopp review the keyboard checkpoint PNGs and both NDI channels; engine tally does not certify DOM rendering |

Operator sheet: `docs/test-shows/basketball-show.md`; short Finder instructions: kit `SHOW.md`.
The keyboard wrapper was syntax-checked and its non-keystroke dry-run exercised only; no real
keyboard automation was run on the development Mac. No engine product/timing code was changed.

## M2 (merged 2026-12-05 as 829162c; post-merge fix-up in progress)

**Post-merge fix-up acceptance matrix** (cold review t_dea3084b; branch `fix/m2-cold-review`, card
t_03812d23). PR #7's D-043 run 3 pass stands. The pin-1 re-proof on 5a39b17 (kit m1-212, 2026-12-06:
S7a, S7b, two-mini D-043 with the real-graphic check) passed. **Re-review round 2 (t_8827e0ef,
fix-up t_43d2f4d0):** two synthetic oracle safety defects fixed (S7b t1 dated at the FILL while its
KEY was late; offline strict re-judge kept a relaxed failure list, and `--size` stood in for a mixed
dump's identity — ADR 0110 round-2 amendment). The 12-06 S7b passed the old oracle and kept no
receiver frames; the **fresh S7b on the fixed kit (m1-222 = b218ecc, 2026-12-06 21:42) passed under
the pair-availability rule** and kept per-run receiver excerpts, so it can be re-judged offline. S7a
and D-043 are unaffected (harness/oracle change only). **R5 dispositions: D-050** (Caleb,
2026-12-06): 1080p50 A stays required and is *not passed*; 2160p ×4 *not passed* until the UHD
oracle fix and the four rows run. Both are follow-up t_10d659cd (after this PR merges). Neither
gates first air. **t_10d659cd (branch `m2/formats`, 2026-12-07): both attributed, code fixed, the
eight-row mini run done, dispositions ruled (D-055).** 1080p50 A was the begin-frame lead, not the pump guard. At 1.25 periods
the lead overhangs one period by 5 ms at 50 Hz (4.17 at 59.94), which puts paints on the previous
slot's cut-off. The default is now one period + 4.17 ms (ADR 0114), 59.94 byte-identical. UHD was not
the pattern: the engine told every graphic 1920×1080, so the oracle page drew in a quarter of the 2160p
view. It now sends the channel's real format (ADR 0111 amendment). **`RUN-FORMATS` on the mini
(2026-12-07, kit m1-241, pin 1, noComms running): 1080p50, 1080p29.97, 1080p25 and 2160p25 A pass;
1080p59.94 A fails `repeats` 4 of cap 3 on two Chromium 2-slot stalls (D-038 bar applied; the known
species, ~0.7 per 10 min); 2160p29.97/50/59.94 A fail (host stalls at 29.97, renderer throughput at
50/59.94 on the 8 GB M2).** The 29.97/25 rows are fresh passes and supersede D-051's carry-forward.
**PLAN §6.1 dispositions D-055 (Caleb, 2026-12-07, "Q1c / Q2 a"):** (1) first air (1080p59.94 A) keeps
its *partial pass* from the two-mini D-043 passes; the 12-07 FAIL and the stall rate (8 Chromium
2-slot stalls in 110 min of kept first-air rows, ≈0.73 per 10 min, so ≈17 % of 10-min rows exceed the
cap; observed 2 of 11) are recorded, not hidden; **revisit at the next CEF bump**; no trace card now,
no threshold change. (2) **2160p25 A is supported on M2-class (8 GB) hardware; 2160p29.97/50/59.94 A
need bigger hardware** (not passed on M2-class; still in the format list, unexercised on bigger
hardware). Details in the R5 row.

| # | Finding | Code / tests on this branch | Evidence still owed |
|---|---|---|---|
| R1 | App launch used `qos`/pin-off, D-043 passed on `tc-pacer`+pin | Engine sets the first-air profile for its children on macOS arm64 when absent, explicit knobs win, CI `qos`/`0` explicit (ADR 0109); RED→GREEN. **Profile is `tc-pacer` + pin 1 again (D-049, Caleb 2026-12-05)** with ADR 0113: the pin also runs animations on Blink's main thread, because pin 1 alone froze the document timeline once a compositor-thread animation ran, so every Web-Animations graphic's `play` timed out (504; D-048 had turned the pin off). Pinned Basketball conformance RED on 5c5b259 (6/6 504) → GREEN (16/16), now a CI step; `docs/spikes/results/m2-fixup-20261205/d049/` | Two-mini D-043 row at pin 0 (kit m1-206, 2026-12-06 01:31): **FAIL** — `lagBand` 17.37 ms (limit 4.17), one late paint ratchets latency a slot (D-039 b). **Two-mini D-043 row at pin 1 on the D-049 kit (m1-212 = 5a39b17, Aqua, 2026-12-06 14:45): pass** under the D-038 bar (§6.1 *partial*): 35,964 frames, one matched event (2-slot hold at frame 1614 + catch-up; 2 repeats, cap 3; cause one late paint), 0 unpaired skips, 0 tc / judged step errors, band between events 1.72 ms (limit 4.17), 0 arrival gaps (max 23.9 ms), 0 disconnects; offline re-judge agrees; real-graphic check PASS (scorebug `play` 200 in 1 s). `d043-attribution-20261206T144517Z.txt`, ADR 0109 "Evidence". **Single-mini 1080p59.94 A row in `RUN-FORMATS` (kit m1-241, pin 1, noComms running, 2026-12-07): FAIL `repeats` 4 of cap 3** (two Chromium 2-slot stalls; R5 row). **D-055 (Caleb, 2026-12-07): first air keeps its *partial pass* from the two-mini passes**, with this fail and the stall rate recorded (≈0.73 stalls per 10 min, ≈17 % of 10-min rows over the cap); revisit at the next CEF bump; no threshold change |
| R2 | No D-027 S7a/S7b at the final renderer/profile | Kit S7a/S7b run the engine default profile and record it | **Kit m1-200 (pin 1), 2026-12-05: FAIL** — S7a 17/21 and S7b K5/K6 failed at `play` 504 (cause: the pin, reproduced; ADR 0109 amendment). **Kit m1-206 (pin 0):** S7a **pass** (21 cases + static, 0 failures); S7b run void — harness defect in R3's pairing (below), K5/K6 ok. **Kit m1-209 (pin 0) S7b, 2026-12-06 02:28:** R3 fix works (every kind restored 20/20), but **K1 run 8 failed**: a 148 ms FILL / 129 ms KEY gap at the receiver ~0.4 s after a clean warm promotion (output-process send stall while the standby renderer started; such stalls only in the K1 series), outage 1049 ms > 500 ms line, verdict FAIL. **Kit m1-212 (5a39b17, pin 1 default with ADR 0113, Aqua, 2026-12-06): pass.** S7a `20261206T125153Z` exit 0: eight kinds ×20, 21 recovery cases, 600 s static control, 0 failures. S7b `20261206T134731Z` exit 0: K1, K2, K2g, K3a, K4, cold restored 20/20 on the expected path, no FILL/KEY gap > 100 ms (max 53 / 49 ms), outage max K1 42 / K2 65 / K4 818 / cold 364 ms; K5 slow/stuck, K6 no failures. Engine logs: `rt=tc-pacer (default) pin=1 (default)`. **Kit m1-222 (b218ecc, same default profile, Aqua, 2026-12-06 21:42): S7b pass under the round-2 pair-availability judge** (R3 row) |
| R3 | S7b judged FILL gaps only | Both-plane verdict, matched-pair t1, open-interval gaps (ADR 0110 §2); RED→GREEN. Fixed after kit m1-206: t1 paired KEY with FILL patch A, which the probe covers, so it never matched on the wire; now patch B, fixtures model the probe (RED→GREEN). **Round 2:** t1 = max(FILL, matching KEY arrival), stay measured from there on both planes, K5 stuck/K6 on the same judge, per-run receiver excerpts + `noplayout-conformance s7b-rejudge` (ADR 0110 round-2 amendment); reviewer probe RED→GREEN (901 ms, K1 FAIL). **Round 3:** the stay needs the matched picture to progress — every FILL in the window pairs with a held or continuing (never backwards) paint, and fresh pairs become available inside the window with no stretch over the done-when's 100 ms; later KEYs cannot certify a stale-KEY stay (ADR 0110 round-3 amendment); reviewers' 7 synthetic probes kept as tests, 3 RED→GREEN (frozen, stale KEY, backwards), controls unchanged | Part of R2; on the wire the fixed judge restored every kind 20/20 (kit m1-209 and m1-212). **Fresh S7b `20261206T214253Z` (kit m1-222 = b218ecc, pin 1 default, Aqua): pass**, `s7b: exit 0`, `s7b-rejudge: exit 0`: K1, K2, K2g, K3a, K4, cold restored 20/20 on the expected path, t1 at the pair (KEY the later plane in 7/120 runs, ≤ 1.5 ms), no FILL/KEY gap > 100 ms, outage max K1 38 / K2 99 / K2g 396 / K3a 610 / K4 823 / cold 567 ms; K5 slow no failures, K5 stuck restored 3105 ms, K6 1202 ms; every run's re-judge agrees with the record. Per-run receiver excerpts kept in `s7b.json.gz`; re-judging the committed redacted file reproduces `s7b-rejudge.json` byte for byte — **also under the round-3 rule** (every t1 and verdict unchanged; inside the stays at most 2 consecutive held FILLs and 50.1 ms between fresh pairs), so no fresh mini run is needed for round 3 |
| R4 | D-038/040/044 exceptions leaked to 2160p | `Spec` row identity, exact 1920×1080 A 59.94 macOS arm64 (ADR 0110 §1); reviewer probe kept, RED→GREEN. **Round 2:** `rejudge-d039.py` recomputes strict pacing checks from the observations (UHD/unknown/contradicting/mode/rate/bar/host), `--judge-host`; dump CLI refuses `--size` on a mixed dump and never uses it for an empty one; offline + CLI tests RED→GREEN. **Round 3:** every identity observation must agree — the receiver keeps the geometry (and so the D-038 bar) only when every FILL/KEY frame has the requested size *and* rate; `rejudge-d039.py` checks `resolutionOk`/`frameRateOk`, the observed rate and every label's geometry and rate, withholds the exception on any conflict and fails `resolution`/`frameRate`/`rowIdentity` from the observations (ADR 0110 round-3 amendment); receiver 3/5 and offline 6/7 new tests RED→GREEN, reviewer's `identity_controls.py` all safe. **Round 4:** offline, every identity assertion the kit writes must agree before the exception is selected — the row's `requestedSize`/`receivedSize` and `invalid`, the receiver's alpha reference size/rate, and each label's raster, rate and mode token (kit grammar only, against the row's mode); an unsupported/malformed raster or size (`1440p`, `0x0`) is an explicit unknown that withholds the exception, a contradiction fails `rowIdentity` (and `resolution` for received ≠ requested) (ADR 0110 round-4 amendment); 7/10 new offline tests RED→GREEN incl. the actual CLI, reviewer's `identity_round3.py` 4 → 0 safety failures | none (D-043 Dec 5 run 3 PASS and Dec 6 PASS partial unchanged under the round-3 script, exact from frames.csv). Offline sweep of every committed kit results file: the only changes are the ten pre-ADR 0111 2160p-labelled rows that received 1080 (each gains `rowIdentity`; Dec 3 2160p29.97 A PASS → FAIL, never a UHD measurement, no claim rests on it). Round-4 sweep (78 rows incl. the eight-format rows with their own kit metadata, exact from `frames.csv`): no verdict, bar, failure list or judged geometry changes |
| R5 | "2160p" rows were HD geometry | `NOPLAYOUT_SIZE` (ADR 0111), requested vs received geometry, mismatch never passes; kit results.json pin field fixed for bash 3.2 (b3cdb75) | **Kit m1-200 (0d69a1a, pin 1 before ADR 0113), 2026-12-05, single mini:** 1080p59.94/29.97/25 A pass, **1080p50 A fail** (3986 repeats/skips, band 20.4 ms, each hold a paint 0–3 ms past the cut-off); **all four 2160p rows unexercised** (received 0×0: the frame-oracle pattern does not decode at 3840×2160 although the engine and dump are 3840×2160) — a harness gap, not a pass and not a measured fail. Not re-run on 5a39b17; the 29.97 and 25 passes precede ADR 0113 (renderer change), so they are not a current-code measurement. **Round 3 (t_c66e2f41): documented code/evidence equivalence rationale for 1080p25 A and 1080p29.97 A** (`r5-1080p25-2997-equivalence.md`): between 0d69a1a and this head the only change reaching those rows' frames is ADR 0113's `disable-threaded-animation`, which has nothing to act on in the frame-oracle page (a 2D canvas drawn from rAF, no CSS/Web Animations); both rows re-judge PASS exactly from `frames.csv` under the round-3 script (0 repeats, cap 0; band 1.7 ms vs 10.00 / 8.34). Pass carried forward by equivalence, labelled as such, not a fresh measurement and not D-050; residual risk stated (cap 0, one late paint fails); t_10d659cd's eight-row run re-measures them and a fail there withdraws the rationale; a Caleb §6.1 ruling would supersede it. **PLAN §6.1 disposition D-050 (Caleb, 2026-12-06, "50 A / 4k A"): 1080p50 A stays a required format, *not passed* (partial) until follow-up t_10d659cd attributes and fixes it (59.94 values unchanged, no threshold change, no mode-B substitute); 2160p ×4 *not passed* until t_10d659cd fixes the UHD frame-oracle pattern and the four rows run on the M2 (no HD surrogate counts). Neither gates first air (1080p59.94 A, D-038). D015 is not narrowed and no threshold is widened.** **t_10d659cd (`m2/formats`):** the "2160p received 0×0" was the engine's hard-coded 1920×1080 `renderCharacteristics` (the frame-oracle page drawn in a quarter of the UHD view), fixed in the engine (ADR 0111 amendment; pattern and decoder unchanged, unit-tested at both sizes; local 3840×2160 dump 780/780 unreadable → 0); 1080p50 A was the lead's 5 ms overhang at 50 Hz (ADR 0114, lead = P + 4.17 ms, 59.94 byte-identical). **Eight-row matrix on the mini (`RUN-FORMATS`, kit m1-241 = acd1681, Aqua, pin 1, engine default profile, noComms running per D-053, 2026-12-07 `20261207T120135Z`):** 1080p50 A **pass** (0 events, band 1.60 ms; paint margin p50 0.02 → 17.19 ms), 1080p29.97 A **pass** and 1080p25 A **pass** (0 events, bands 1.70 / 1.60 ms; fresh measurements that replace D-051's carry-forward), **1080p59.94 A FAIL `repeats` 4 of cap 3** (D-038 bar applied, two matched Chromium 2-slot stalls, 0 unpaired skips, 0 tc, judged step 0, band between events 1.70 ms; first air stays *partial pass* per D-055, see below), 2160p25 A **pass**, 2160p29.97 A **FAIL** (host stall windows at t+532–595 s: pacer woke 28–51 ms late, 42 unpaired skips, 18 arrival gaps), 2160p50 A **FAIL** and 2160p59.94 A **FAIL** (throughput: the renderer paints 44–52 / 39–45 frames per second); the UHD oracle decoded every UHD frame (0 unreadable). `docs/spikes/results/m2-formats-20261207/evidence.md`. **PLAN §6.1 dispositions D-055 (Caleb, 2026-12-07, "Q1c / Q2 a"):** (1) 1080p59.94 A (first air) keeps its *partial pass* from the two-mini D-043 passes (R1 row); this 12-07 FAIL is recorded beside them with the stall rate (8 Chromium 2-slot stalls in 110 min of kept pin-1 first-air rows, ≈0.73 per 10 min, ≈17 % of 10-min rows over the cap; observed 2 of 11; noComms on 3 in 30 min vs off 5 in 80 min, not separable); revisit at the next CEF bump; no trace card, no threshold change. (2) 2160p25 A: **supported on M2-class (8 GB) hardware** (pass above). 2160p29.97/50/59.94 A: **need bigger hardware** — not passed on M2-class, still in the format list (D-015 not narrowed, no deferral), unexercised on any larger machine (PLAN §6.1, R3 D-055 row). D-051's carry-forward is superseded by the fresh 1080p29.97/25 passes. M2-Mac format matrix: 1080p50/29.97/25 A pass, 1080p59.94 A partial (D-038/D-055), 2160p25 A pass (M2-class), 2160p29.97/50/59.94 A bigger hardware (D-055). Windows/Linux pending (D-019) |
| R6 | Launch tokens / machine names in tracked evidence | Fail-closed scanner incl. `.gz`, tracked evidence redacted, CI step (ADR 0112); token-carrying proto types print `token: "<redacted>"` in `Debug` (approved by Caleb 2026-12-05) | Scanner gap fixed 2026-12-06: NDI writes machine names upper-cased (`<NAME>-MAC-MINI-4.LOCAL`), which the case-sensitive host pattern missed — 78 such names in tracked evidence (some already on main from PR #7) now redacted, pattern case-insensitive with a seeded test. History (Caleb 2026-12-05): **leave history** — per-process tokens of finished processes, tree redacted, no rewrite/force-push |
| R7 | No native M2 surface evidence | Per-process missing-runtime facility, app in kit, `RUN-M2-NATIVE.command`; the app honours a pre-set `NOPLAYOUT_UI_TOKEN` for the engine it starts (approved by Caleb 2026-12-05) | Build-Mac Aqua smoke (no NDI runtime, no Screen Recording grant): app/test pattern/missing-runtime/Check again/no crash pass, receiver-count steps skipped, screenshots not captured — functional only. **M2 mini, kit m1-209, Aqua, 2026-12-06 03:02: pass, 20/20 steps** — test pattern on Program, receiver count 0→1→0, runtime-missing with list/install link/Check again, no crash, monitor still working; cropped screenshots + logs in `docs/spikes/results/m2-fixup-20261205/native-20261206T030220Z/`. Its top-level `ndiRuntime: "not found"` is a kit labelling bug (runtime present, 6.3.2.0 in every step's health), fixed in the kit (round 2). Identity 5c5b259 pin 0; the renderer changed since (D-049) and the launch default is pin 1. The kit m1-222 refresh run (`RUN-M2-NATIVE.command` at the default profile) was offered to Caleb on 2026-12-06 as optional and **not run (his call)**, so the native evidence stays at that identity; `crates/noplayout-app`, `crates/noplayout-ndi`, `crates/noplayout-output` and `web/` are unchanged since 5c5b259, and in `crates/noplayout-core` only the timing-profile default (pin 1) changed |
| R8 | Receiver watchdog ignored a stalled FILL | Per-plane watchdog (ADR 0110 §3); RED→GREEN | none |

**Post-merge fix-up, part B (t_03812d23, branch `fix/m2-cold-review-b`, 2026-12-05; review
t_dea3084b R2/R5/R6/R7).** Harness geometry knob `NOPLAYOUT_SIZE` with one parser in
`noplayout-proto` (ADR 0111): the engine refuses an unsupported size, the output uses the same
parser, the kit's eight-format rows run at their real geometry and record requested vs received
geometry, the engine's `timing profile:` line, runtime, kit version and session; `RUN-FORMATS.command`
collects the matrix. S7a/S7b in the kit now run the engine's own default timing profile (ADR 0109,
part A) and read it back from the kept engine logs; explicit variant tokens export both variables.
Evidence hygiene (ADR 0112): `scripts/evidence-scan.py` (fail-closed, looks inside `.gz`, `--redact`)
ran over the tracked evidence; CI runs it. Native M2 evidence facility: `NOPLAYOUT_NDI_LIBRARY`
(per-process missing-runtime path), the app ships in the kit, `RUN-M2-NATIVE.command` captures the
health/screenshot sequence. **Not done here:** the fresh Aqua S7a/S7b, the eight-format matrix and
the native run themselves (Caleb runs the kit; results are evidence only when they come back). The
token-logging change and the app's preset UI token were approved by Caleb on 2026-12-05 and applied
(ADR 0112 §3/§4); the historical copies in git history stay (Caleb: "leave history").

**Bench items (D-045, Caleb, 2026-12-04, kit `m1-166-g5f951b5`, `BENCH.md` §A/§B): done.** D-010 closed:
Separate Fill & Key keyed correctly in both Shaped and Unshaped on Caleb's switcher, **Shaped stays the
default** (ADR 0009 bench result). Sources appear after the check-again fix (5f951b5). Second-machine
interop (NDI Studio Monitor, OBS + DistroAV on the second Mac mini) worked. **Post-M2 bench item (not a
noPlayout item, does not gate M2):** an NDI→SDI path through one Magewell Pro Convert into an ATEM
*luma* key cannot key (SDI carries no alpha); the ATEM path is FILL and KEY on two converters into a
linear DSK, Pre Multiplied Key on for Shaped. Caleb is sourcing a second converter; re-run `BENCH.md`
§A on that path after M2. **The D-043 second-machine row is done and passed (D-043 run 3, 2026-12-05,
kit m1-180, lead 1.25, M2 mini → second mini on Ethernet, OBS quit): `pass: true`, repeats 0, arrival
gaps 0, alpha 0, disconnects 0** — the D-038 row's arrival-gap verdict is 0 and **D-043 is closed**
(S1b doc §"D-043 run 3", `results/d043-attribution-20261205T161702Z.txt`). Nothing else is owed for M2's
timing evidence; PR #7 goes to review.

**Part B, engine + UI (t_2d28b380, branch `m2/b-engine-ui`; ADRs 0090–0093).** The engine builds
the channel's `OutputConfig` from `NOPLAYOUT_NDI`, `NOPLAYOUT_NDI_NAME`, `NOPLAYOUT_NDI_LAYOUT`,
`NOPLAYOUT_NDI_FILL` (M2-D2) and sends `ConfigureOutput` after the output's `Hello` and after
every K5/K6 respawn; `POST /api/v1/outputs/ndi/check` (and `ctl ndi-check`) sends
`NdiCheckAgain`. `GET /api/v1/health` gains `ndi.runtime` and `channels[]` (format, frames,
NDI sender rows, `test_pattern`; M2-D5, ADR 0090), additive to the M0/M1 fields. The monitor
relay (`noplayout_core::monitor`, ADR 0091) opens one monitor-only socket per channel
(`NOPLAYOUT_MONITOR_NAME`), checks the launch token in `MonitorUp::Hello`, keeps the newest
frame per source, returns one credit per frame, and serves `/ws/monitor/<channel>/<program|preview>`
(one frame in flight, `next`, `{"state":"no_signal"}` after 1 s; UI token in the header or
`?token=`, ADR 0093). The test pattern (`fixtures/noplayout-test-pattern`, embedded and served
at `/builtin/test-pattern/`, ADR 0092) goes on reserved layer 999 through the host bus via
`POST /api/v1/outputs/test-pattern {"on": bool}` or `ctl test-pattern on|off`. The app shows the
M2 surfaces of UI.md rev 4.1 (Program monitor tile with "Connecting to Main's renderer…" /
"No picture from Main's renderer" on `--bg`, Health channel block with the rev 4.1 summary-line
and status-cell vocabulary, one NDI-runtime box at the top of Health and the "Runtime found" line
after Check again, About wording); `engine_status` carries the launch token, `ndi_check_again` and
`open_ndi_link` are Tauri commands. Tests: unit tests for the env config and the health mapping
(runtime missing, receivers changing, drops), integration tests with a fake child on the monitor
socket (frames reach a WS client, credits return, a slow client never stalls the child, no-signal,
token gates), the test-pattern route against a fake program page (load on 999 → playAction →
dispose), and vitest for every on-screen string and the monitor client. **Not done here:** an
end-to-end run with a real output process sending monitor frames and NDI stats (Franky's
integration, part A), and a look at the Tauri window itself (the UI was type-checked, unit-tested
and bundled, not opened).

Deliberate limits of part B, each marked in code:
- `TODO(M4)` `outputs.rs`: the `NOPLAYOUT_NDI*` environment variables stand in for the settings
  store; channel display names are `1`/`main` → "Main", else the id capitalised (ADR 0090 §2).
- `TODO(M4)` `testpattern.rs`: the rundown must refuse layer 999 (reserved for the pattern).
- `TODO(M4)` `health.ts`: the engine's sender state `off` means "configured, not yet reporting"
  (ADR 0090 §3) and reads "Starting…"; a turned-off output (UI.md §6 "Off", receivers "—") and the
  "Outputs start after noPlayout restarts. [ Restart now ]" fallback need the settings store and a
  restart signal from the engine. The late-frames hover takes "A frame took ⟨n⟩ ms to send at
  ⟨time⟩" from the sender's `detail` (part A's output process).
- `TODO(M4)` `noplayout-app/src/main.rs`: an app that attached to an engine it did not start has
  no launch token, so the Program monitor and "Check again" are unavailable in attached mode
  (ADR 0093 §2).
- `TODO(M3)` `monitor.rs`, `supervisor.rs` (renderer `Launch { monitor: None }`): the `preview`
  route and cell exist with no publisher (the preview browser does not exist, D-031); a preview
  client sees `no_signal`.
- The engine's only channel is still id `1` (display name "Main"), so the app connects to
  `/ws/monitor/1/program`, taking the id from `channels[0].id` in health.
- No "Send test pattern" button in the app: UI.md rev 4 places it only in the wizard's Test step
  (§1.4, M4); the route and `ctl test-pattern` are the M2 ways to drive it.

**Part C, receiver-side oracle, S1b/S7b/S3 harness (t_2d28b380, branch `m2/c-oracle`; ADRs
0094–0098).** `noplayout-oracle receive --name … [--layout fill-alpha|fill-key] [--fill …]
--mode A|B [--rate] [--frames N] [--warmup 120] [--stream FILE]` (ADR 0094) is the receiver
mode of the oracle: a grafton receiver on `NOPLAYOUT <name>` or `… FILL` + `… KEY`, pixels and
timecodes only, the dump path's analysis plus the receiver rows (geometry, `FrameRate`, FourCC,
arrival gaps > 2 periods on the receiver's clock, FILL/KEY `(n, tc)` equality, the alpha round
trip on the ramp by declared fill type with the KEY alpha read as luminance, `incomplete`), the
same JSON keys plus a `receiver` object; `--stream` writes one line per received frame for
S7b. Tests: synthetic wire frames for every M2-D1 row trip each receiver detector (unit);
`noplayout-output`'s `ndi_oracle_tests` run the eight injected faults through the real pacer,
lanes and `NdiSink` on the real runtime with the oracle's receiver in-process on the dump
tests' deterministic painter, real-paced; `crates/noplayout-oracle/tests/ndi_oracle.rs` runs a
real engine, CEF renderer, output and the receiver as a separate process, the faults from a
`fault-inject` output and injection 7 from the fixture's new `freeze` custom action (ADR 0095);
timing rows there are asserted only with `NOPLAYOUT_ORACLE_STRICT=1` (shells coalesce timers).
Both print `skipped: NDI runtime not found (searched …)` and pass without a runtime (CI).
Harness: `noplayout-conformance s7b` (ADR 0096) = S7a's matrix + K5 slow / stuck + K6 with t1
at the receiver (`docs/spikes/S7b-recovery-at-receiver.md`); `scripts/m2-timing.command` with
`RUN-{ALL,S1B,S1B-QUICK,S7B,S3-AND-FAULTS}.command` (ADR 0097; `docs/spikes/S1b-receiver-pacing.md`,
`S3-monitor-cost.md`, ADR 0098); `cargo xtask kit` ships the fault-inject output
(`bin/fault-inject/`) and the two test executables (`bin/tests/`); `noplayout-output
--bench-monitor` is S3's encode probe.

**Verified on the M2 mini (NDI 6.3.2.0, SSH session, function check only, 2026-11-30):** the
in-process test's **eight injected faults each fail with exactly the dump path's detector set
at the receiver** (plus `fillKeyTimecode` for KEY-from-previous-paint and the KEY plane's
arrival gap for the 300 ms block, with `SenderStall` on the KEY sender only and
`pair_partial > 0`); the end-to-end run at 1080p59.94 decoded 1,800 of 1,800 frames with 0
unreadable / tears / key mismatches / ramp errors and the `key-prev` fault tripped
`keyMismatch` + `fillKeyTimecode`; one S1b row (B, 50, 2 min, 6,000 frames) decoded clean with
1 receiver and the output's counters agreeing with the oracle. Its timing rows (1,642
repeat/skip pairs at 50 Hz, lag band 60 ms; A: 4 repeats, 3 skips, band 37.7 ms) are a
coalescing session's, not evidence, and consistent with S1a's findings.

**Alpha round trip through SpeedHQ: decided (D-036, ADR 0103).** On the mini full white reads
back 254.33 (BGRX) / 252.33 (BGRA) as cell means while the KEY luminance is within 1 LSB, so
the re-premultiplied ramp is off by up to 1.58 LSB (FILL + KEY Unshaped), 1.67 (Shaped) and
2.67 (Fill+Alpha Unshaped), growing with `a` (ADR 0094 §Consequences). The threshold was
**not widened**: at the receiver the rule is now differential: `noplayout-oracle send-ref`
(the plain reference sender, no noPlayout output code) sends the same ramp through the same
codec, and `receive --alpha-reference <its report>` holds every sample within 1 LSB of the
reference's mean error at that step, either side (`|err − ref_mean| ≤ 1`, two-sided since
t_bbf8a157); without a reference the absolute 1 LSB rule is unchanged, as
is the dump path. The kit runs the references first and every S1b row and the end-to-end
fault check judge differentially. The in-process layer (`noplayout-output`'s
`ndi_oracle_tests`) now runs the plain reference sender in-process before each clean run and
judges differentially too (`AlphaReference::from_report`); verified on the mini, 0 errors of
4,425 cells per layout.

**S1b reference run 1 (2026-12-02, kit `m1-91-g12fa36a`, Aqua, interrupted; variant `qos`):
7 of 12 rows reported, every residual event attributed, no engine defect at the receiver**
(`docs/spikes/S1b-receiver-pacing.md` §"Reference run 1", `results/s1b-*-20261202T170349Z.*`).
Every skip and timecode error in the A rows is one late wake of the `qos` pacer per 10-minute
row (the receiver's single 45–61 ms arrival gap is that slot); repeats are CEF paint misses /
UI-thread stalls as in S1a; mode B 59.94 skips are the 60→59.94 conversion (38 vs 36 ideal);
1080p50 B passed clean. The NDI send path and the receiver added nothing (`submit_blocked` 0,
differential alpha 0 errors every row). The rows ran `qos` because that was the kit's S1b
default; the kit's S1b default is now `tc-pacer+pin` (S1a run 3's choice; D-048 had turned the pin off
because it made Web-Animations graphics' `play` time out, D-049 / ADR 0113 fixed that; since ADR
0109 the engine gives its children `tc-pacer` / pin 1 on macOS arm64 when the knobs are absent,
proven on 5a39b17 by the fresh D-027 S7a/S7b and a two-mini D-043 row at pin 1, 2026-12-06). Harness defects found by the run and fixed: S3 shutdown port (2 h 46 m hang), the
fixed 50 Hz receiver wait (four empty 25/29.97 rows), and three fault-test defects (absolute
alpha in-process, `tc-bump` 100 ns short of the next slot, `block-key` firing on the counting
lane). S7a on the merged head (20261202T161131Z): 18/18, all kinds within a few ms of 11-28,
kill-mid-intro 19/20 — the error is a ~370 ms first-play paint stall the engine recovered from
on its own (K2g, warm) before the harness's kill (`S7a-recovery.md` §"D-027 run"; options for
Caleb, no threshold change). Pending: RUN-ALL on kit `m1-113-gbbd3996`.

**R1 at 1080p59.94, mode A, macOS arm64: partial (D-038, ADR 0104).** Reference run 3 on the
M2 mini (2026-12-01, kit `m1-62-ga9d89a2`, Aqua, 8 rows × 10 min,
`docs/spikes/results/m1-timing-m2mini-20261201T202253Z.json`): A 59.94 shows 3 (`tc-pacer+pin`)
and 1 (`tc-pacer`) single-frame repeats, 0 skips, 0 timecode errors, 0 tears / key mismatches;
A 50 `tc-pacer+pin` passes outright. Caleb's D-038 ("cap 3, keep zero"): first-air bar for
that row is ≤ 3 repeats per 10-minute run, each logged with its cause, every other check
unchanged, zero stays the target. **Every mode-A repeat is attributed to CEF, not the
engine** (`results/s1a-attribution-m2mini-20261201T202253Z.txt`, D-038 ledger): three are
compositor paint misses (begin-frame on time, one paint short in that second) and two are the
~30 s browser UI-thread stall (begin-frames 7–8 ms late), traced on the dev box to Chromium's
`segmentation_platform` maintenance task, now disabled (ADR 0102's list). The judge carries the
bar as `RepeatBar::D038FirstAir` (first-air judgments only, `NOPLAYOUT_ORACLE_FIRST_AIR=1` from
the kit's S1a/S1b rows; mode A, 60000/1001, judged on macOS arm64; `repeatCap`,
`repeatAt`, `partial` in the report; the same code at the NDI receiver, so S1b is held to it
too). **Not relaxed:** the lag band; run 3's 18.4 / 40.0 ms bands are those repeats measured a
second way (P + jitter, 2P + jitter; between steps 5.0–5.5 ms, p01–p99 1.6 ms), so an A 59.94
row within the cap still fails `lagBand` on the same events as the judge stands — Caleb's call
whether that row's band is judged between steps (`S1a-paint-pacing.md` §"D-038"). Mode B at
59.94 not chosen: its 39–40 skips are the 60→59.94 conversion (36.4 declared per 36,444 slots,
limit 38) plus the 30 s hold's catch-up. A CEF pump guard (`NOPLAYOUT_CEF_PUMP_GUARD_US`, kit
`+guard`) is in and was **off by default** (now on, ADR 0106, after run 5): on the dev box it removed every late begin-frame but
deferred paint delivery into hold+skip pairs; a mini A/B decides it.

**D-039 / D-040 / D-041 (Caleb, 2026-12-03; ADR 0104 amendment).** The judge pairs each hold
with its matched catch-up (a Δn ≥ 2 skip or a Δn 1 stall exit whose lag comes back) as one
D-038 event: on the D-038 row `skips` is now `skipsUnpaired == 0`, and the lag band is judged
between events (`lagBandRule: betweenEvents`, held frames of matched events left out); every
other row, limit and the step rule unchanged. **Re-judged (`scripts/rejudge-d039.py`), runs 2
and 3 still fail the 1080p59.94 A rows**, now on one cause: every skip is a paired catch-up
and `repeats` (1, 3) is within the cap, but the between-events band is ≥ 6.6–8.4 ms against
4.17 and `stepErrors` 5–17, both from single frames whose paint stamp is 6.5–7.1 ms late every
15 s (≡ 12.1 s mod 15 after warm-up), on air in their slot with the right content. Naming that
task is `RUN-TRACE.command`'s job; whether a late stamp with the frame on air on time counts
against that row's band and step rule is Caleb's call (memo on the card). The kit's receiver
rows now write a per-frame `frames.csv` (`NOPLAYOUT_ORACLE_FRAMES_OUT`) so re-judges are exact.
D-041: the mini's planning number is 2 channels (S3 runs 1/2/4 with memory).

**Kit m1-130 runs (Caleb, 2026-12-03; `S1b-receiver-pacing.md` §"Run 3 (quick)",
`S3-monitor-cost.md`).** The D-038 row (1080p59.94 A, `tc-pacer+pin`) **passed a 60 s quick row
outright** at the receiver: 0 repeats / 0 skips / 0 tc / 0 step errors, band 3.97 ≤ 4.17 ms,
differential alpha 0 errors — the first clean pass of that row, decided exactly under D-039/D-040
(no event); the 10-minute row is still owed. 1080p50 B passed again; 1080p50 A caught the
launch-locked ~27 s stall (2 repeats). Both fault checks exit 0 on the real receiver. S3 at
1/2/4 channels: outputs 47/100/215 % CPU, renderers 1.4/2.8/4.4 GB, no swap, 0 load failures
(run 2's 504s were intermittent CPU starvation, not memory) — D-041 stands. Two trace rows put
every event on the renderer's late begin-frames (t+29.5–29.9 s stall, 15 s cadence); the task
names wait on the trace files' permissions (0600, GUI user; the kit now chmods them).

**Kit m1-141 run 4 (Caleb, 2026-12-04; `S1b-receiver-pacing.md` §"Reference run 4", ADR 0104
§Correction).** The 10-minute D-038 row, judged exactly under D-042 from `frames.csv`: 2 repeats
(cap 3) in one matched event, 0 unpaired skips, 0 tc, 0 key mismatch, alpha 0 errors; it fails
only `stepErrors` (6) and the between-events band (8.28 vs 4.17), all three step pairs on the
15 s late begin-frames. The traces name the tasks: the ~30 s stall is
`segmentation_platform … ExecuteDatabaseMaintenanceTasks` and **it still runs with
`SegmentationPlatformFeature` disabled** (ADR 0104 decision 4 was inert on CEF 156: that is the C++
identifier; the registered names `SegmentationPlatform,SegmentationPlatformUkmEngine` are in the
list since 2026-12-04, Robin's research, dev-box trace before/after in the S1a doc; the mini
confirms on its next row); the 15 s cadence has no Chromium task behind it (pump idle wait, per line). The
output now tells a blocked send from a late lane wake (run 4's one mode-B `submit_blocked` skip
was the latter). Next mini run was `RUN-S1B-GUARD-AB.command` (below), then the bench items.

**Kit m1-152 run 5, the guard A/B (Caleb, 2026-12-04; `S1b-receiver-pacing.md` §"Reference run
5", ADR 0106).** The D-038 row twice, 10 minutes each, `tc-pacer+pin`: guard off → 0 repeats,
0 skips, 0 tc, **6 step errors, between-events band 7.13 ms** (four late begin-frames of
+4.3–7.0 ms, each on the pump's 10 ms idle wait, the 15 s cadence); **guard on → 0 / 0 / 0, 0
step errors, band 1.72 ms, 0 held slots, 0 events, alpha 0 errors of 539,460.** No launch+30 s
event in either row (the `SegmentationPlatform` fix holds on the mini). **ADR 0106: the pump guard
is on by default** (`NOPLAYOUT_CEF_PUMP_GUARD_US=0` / kit `+noguard` turns it off). The guard row
meets every D-038 bar and every §5.5 A-row threshold; its one remaining failure is the receiver-only
`arrivalGaps` row (ADR 0094): one 36.7 ms gap between consecutive FILL arrivals in ten minutes
(40.1 ms in the guard-off row), every frame in its slot, sender counters clean for the judged window
(pacer late max 4 µs, held 0, blocked 0, displaced 0). The run could not place the gap in time, so
the receiver now does (`arrivalGapAt` in `report.json`, `arrival gap:` in `receiver.log`,
`arrivalUs` in `frames.csv`); whether a same-host arrival gap counts against the first-air row, and
the second-machine bench (`RUN-BENCH.command`) as the way to separate receiver host from sender, are
Caleb's call (ADR 0106 §Decision 6; no rule changed). Next mini runs: `RUN-D038-ROW.command` (the
10-minute row under the defaults, ~13 min) and `RUN-BENCH.command` when the switcher and a second
machine are free.

**Kit m1-157 run 6, `RUN-D038-ROW` (Caleb, 2026-12-04; `S1b-receiver-pacing.md` §"Reference run 6").**
The D-038 row, 10 minutes under the defaults (guard on): **2 repeats in one matched event** (hold @543
×2 at page+11.1 s → Δn 1 catch-up @546, stamp jumped 3 periods), 0 unpaired skips, 0 tc, 0 tears, 0
key mismatch, between-events band 1.73 ms, **0 arrival gaps**, alpha 0 errors of 539,460. The event is a
late paint inside Chromium (60 begin-frames issued on time that second, 58 paints back; pacer, lane and
send clean; `pumps forced 0`, one deferral at the quiet seconds' rate, so the guard did not cause it;
no trace, task not named). **The row fails as written on `stepErrors` 1 only, and that step error is the
counted event's own catch-up frame** — a catch-up out of a hold is a §5.5 step error by construction
when the lag returns in one frame, so with the count as written the ≤ 3 cap is in practice reachable
only with 0 events. Whether the §5.5 step-rule count follows D-040 (judged between events on the D-038
row) is Caleb's call, in the card memo; no rule changed. D-043 (Caleb, 2026-12-04): same-host
`arrivalGaps` stays as written; the D-038 row's arrival-gap verdict comes from the `RUN-BENCH`
second-machine interop row, still owed.

**D-044 (Caleb, 2026-12-04, main 72baa14; ADR 0104 third amendment).** On the D-038 row the step-rule
count follows D-040: a counted event's own step errors (hold, lead, catch-up) are the event and are not
counted again, `stepErrorsJudged = stepErrors − stepErrorsInEvents`; a step error outside an event still
fails the row; every other row as written; what a step error is unchanged. Judge (`StepRule`,
`stepErrorsJudged` in the report), tests and `scripts/rejudge-d039.py` updated; runs 2–6 re-judged
offline (`s1b-rejudge-d044-m2mini-*.md`): runs 2–5 keep every verdict, **run 6's 10-minute D-038 row
passes (partial, D-038)** — the first to do so — pending the D-043 second-machine arrival-gap verdict.
That verdict's row is the kit pair `RUN-D043-SENDER.command` (M2 mini: D-036 reference sender, then
the engine as `NOPLAYOUT D043`, no local receiver) + `RUN-D043-RECEIVER.command` (second
Apple-silicon mini, the kit's own oracle, exact-name match, first-air judgement, `frames.csv`);
`BENCH.md` §C has Caleb's copy-and-run steps, ADR 0106's amendment the design. `arrivalGaps 0` there
closes the row; the receiver reports the whole D-038 bar beside it. **D-043 run 1 (2026-12-04, kit
m1-172, M2 mini → second mini) FAILED and is attributed** (S1b doc §"D-043 run 1",
`results/d043-attribution-20261204T182809Z.txt`): 51 repeats, all late paints out of Chromium with the
renderer's begin-frames on time, 48 of them in seven bursts 16.67 s apart (= 1/(60.00 − 59.94) Hz, a
display-rate beat) inside the first 112 s while the kit's AirDrop was in flight on the sender's
screen; the 16 s arrival gap at t+611 s was the receiver losing the connection while the sender kept
sending (receivers 1 → 0 → 1 in the sender's log), inside the judged window; the 64.8 ms gap was a
receiver-side burst delivery. Not an output-path regression (m1-157 → m1-172 did not touch the frame
path). Confounded; rerun with the sender's screen left alone and both windows open to DONE. The next
kit measures each hold directly (`late paint:` lines, `paint margin min`, `crates/noplayout-output/
src/late.rs`), writes the 1 Hz lines whole (the engine's tracing tore 26 % of them), and stamps the
receiver's connection changes with wall time. **D-043 run 2 (2026-12-05, kit m1-176, screen idle, both
windows to DONE) FAILED on `repeats` 4 (cap 3; 3 events, one of them a 2-slot hold) and one 44.5 ms
`arrivalGaps` at t+486 s, clean otherwise** (0 unpaired skips, tc 0, judged step 0, band 1.73, alpha 0,
disconnects 0; S1b doc §"D-043 run 2", `results/d043-attribution-20261205T120446Z.txt`). The 16.7 s beat
is gone: run 1 was the AirDrop confounder. Sender path clean (pacer late max 0 µs, 0 blocked sends, 0
late begin-frames). Two of the three events are **the pump guard's paint cliff** (paint published +2.48 /
+2.56 ms after the cut-off, the worst normal margin 8.46 ms, nothing between: the paint's pump is
requested ~1 ms outside the 10.5 ms guard, so a slightly late paint has its pump deferred past the next
begin-frame; ADR 0106 amendment 2026-12-05); the third is a Chromium 2-slot late paint (+22 ms). The
arrival gap is a 3-frame burst delivery downstream of the sender (network or receiver host; not
separable from this run) and counts under D-043. Open for Caleb: whether D-038's cap of 3 counts repeated
frames (judge today: 4 → FAIL) or events (3 → pass); and the begin-frame lead A/B
(`RUN-LEAD-AB.command`, `+lead125`, ADR 0106 amendment) as the lever for the cliff — the default stays 1.0
until he says otherwise. The renderer now prints `deferred pump carried N paint(s)` for the direct
reading.

**D-046 (Caleb, 2026-12-05): the cap counts frames (A1); run order B1.** **Run 7 (`RUN-LEAD-AB`,
2026-12-05, kit m1-178, M2 untouched): the default-lead row PASSES the D-038 bar as frames (2 of 3) and
both of its frames are the guard's cliff, read directly** — each event's second has a `deferred pump
carried` line whose deferral is the whole guard (11.0 / 10.7 ms) and a `late paint:` of +2.70 / +2.63 ms
after the cut-off (= cut-off 1 + re-arm 0.5 + pump ~1.2). **`+lead125` removes the cliff** (an edge
deferral of 11.66 ms at t+60 s carried its paint with no hold: at lead 1.25 the deferred paint lands
~1.6 ms *before* the cut-off; the per-second worst margin moved by exactly 0.25 P) **and failed `repeats`
4 of 3 on two Chromium 2-slot stalls** (+19.6 / +18.6 ms, 58 paints for 60 begin-frames, no rAF through
the hold — the run 6 / D-043 run 2 species; both inside the row's first minute; no carried line near
either). Species tally on default-lead D-038 rows: 2 stalls in 40 min; `+lead125`: 2 in 10 min — not
separable from chance on one row, and no mechanism links the lead to it. S1b doc §"Reference run 7",
`results/s1b-attribution-m2mini-20261205T133907Z.txt` (`s1a-attribute.py` now classes `guard-cliff` /
`cef-paint-miss` from the `late paint:` and `carried` lines). **ADR 0107 (proposed, Caleb's approval)
makes lead 1.25 the default**; until then the code default is 1.0 and the kit's
`RUN-D043-SENDER-LEAD125.command` runs the two-mini row at 1.25. The Chromium stall is the failure mode
left (2 frames each, untraced on the mini).

**D-047 (Caleb, 2026-12-05): ADR 0107 accepted — the begin-frame lead is 1.25 periods by default.**
**D-043 run 3 (`RUN-D043-SENDER-LEAD125` / `RUN-D043-RECEIVER`, 2026-12-05, kit m1-180, M2 mini →
second mini on Ethernet, OBS quit, hands off) PASSES as written:** repeats 0, events 0, unpaired skips 0,
tc 0, step errors 0, **arrivalGaps 0** (max 23.1 ms), disconnects 0, alpha 0 of 539,460, tears 0, band
2.32 ms (limit 4.17). Sender: `held 1` (slot 218, +1.38 ms, in the warm-up before the judged window),
pacer late max 2 µs, 0 blocked sends / late lane wakes / late begin-frames, `pumps forced 0`; 24 guard
deferrals all carried their paint with no hold, `paint margin min` 13.15–15.30 ms per second (ADR 0107's
pass criteria met: cliff 0, edge carried with no hold, margin ≈ 13–15, late begin-frames 0, tc 0). The
band's extra 0.6 ms over the usual 1.7 is one frame (7084) whose begin-frame timer woke 2.2 ms late on the
M2 (renderer `late max 2222 us` that second; the paint still had 13.15 ms of margin) — sender-side host
scheduling, not the receiver, the network or the lead (`lagUs` is tc − page clock, both M2 stamps; run 7's
same-host `+lead125` row had 1.70). **D-043 is closed:** the D-038 row passed at the second machine with
0 of its 3-frame budget spent. S1b doc §"D-043 run 3", `results/d043-attribution-20261205T161702Z.txt`.
Code: `NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS` unset or junk → 1.25 (`noplayout_core::program`); the kit's
scripts default to 1.25 and `+lead100` gives the old value (`RUN-LEAD-AB` now runs default vs `+lead100`;
`RUN-D043-SENDER-LEAD125.command` is kept as an alias of `RUN-D043-SENDER`). Robin's research on the 10 ms
pump hold (CEF `MessagePumpExternal::Run` busy-spins its 10 ms slice because `Quit()` is a no-op; no
switch; `~/OrgWork/research/2026-12-05-cef-external-pump-10ms-hold.md`) is cited in ADRs 0106 and 0107;
the guard and the lead stay as the M2 mechanism, the pump-scheduling and upstream fixes are post-M2 cards.

**D-042 (Caleb, 2026-12-03; ADR 0104 second amendment).** The D-039 pairing reads the **net lag
return across the event window**: an event is matched at the first frame within 4 of the last
held slot where the lag is back to its pre-event level within P/4, summing every frame's step
from the hold on — or, when that alone does not return, from the one late-stamped Δn 1 neighbour
right before the hold (`leadAt`; bounded to 1 frame, a sub-period step, never a skip, used by
one event at most). Trace row 2's hold @476 + catch-up @477 with the −9.4 ms stamp @475 is now
one event (`skips` clears on that row); a lone skip, a window that never returns (8 or 12 ms of
16.7 back: the per-step `round()` of the first cut paired 12 ms, this rule does not) and a drop
directly before a hold stay unpaired. Runs 2 and 3 keep every verdict. `scripts/rejudge-d039.py`
follows the judge (same results on twelve model shapes from `frames.csv`) and now judges rows
exactly from the kit's `frames.csv` (`--frames-dir <kit run>`); kit m1-141 on the mini judges
the first cut, so its S1b run is re-judged offline under D-042 and the next kit carries it.

Deliberate limits of part C, each marked in code or in the results:
- ~~`TODO(M4)` `m2-timing.command`: the four 2160p S1b rows run at 1080p geometry~~ Resolved by
  the post-merge fix-up (ADR 0111, 2026-12-05): every S1b row runs at its real geometry
  (`NOPLAYOUT_SIZE`), records requested and received geometry, and a mismatch is never a pass.
  Every committed "2160p" row before kit m1-180 is an HD rate row. The true eight-format matrix was
  collected on 2026-12-07 (`RUN-FORMATS.command`, kit m1-241): 2160p25 A passes, 2160p29.97/50/59.94 A
  fail on the 8 GB M2 (evidence `docs/spikes/results/m2-formats-20261207/`). D-055 (Caleb, 2026-12-07):
  2160p25 A is supported on M2-class (8 GB) hardware; 2160p29.97/50/59.94 A need bigger hardware. Kit m1-200's
  2160p rows received nothing because every graphic was told 1920×1080 (fixed on `m2/formats`,
  ADR 0111 amendment).
- `TODO(M6)` `m2-timing.command`: no Windows or Linux kit; their S1b/S7b/S3 rows are
  `pending (D-019)` in every results file.
- `TODO(M3)` S3's second 480 × 270 stream is a labelled stand-in (the preview tap has no
  publisher, M2-D6); ADR 0098.
- S7b was not exercised on the mini in this card (the ≤ 10 min function-check budget went to
  S1b and the fault check); its first numbers come with the reference run.
- The e2e fault cases fire output-side faults at slot 1200 after the first paint (about 20 s)
  so they land inside the receiver's judged window; a machine that takes much longer to put
  the page on air would need `NOPLAYOUT_NDI_ORACLE_FRAMES` raised (the case then reports the
  injection as not fired).
- Defects seen in A/B code while running: none in `NdiSink`, the engine or the health JSON;
  the engine's `supervisor.rs` still carries `TODO(M2): K5 slow/stuck against NdiSink, S7b
  timings` (engine code, not touched here).

**Warm standby stays eligible during a long action (ADR 0079, card t_aa810f85; merged from main
at 78160a0).** Until now the
standby read Not ready from 500 ms into any `playAction`/`stopAction` whose animation outlives the
apply grace (Basketball intros 800–1,400 ms, weather ≈ 2 s), because `lastAppliedSeq` only moves
when the graphic's promise resolves; a K1/K2/K2g/K4 in that span went cold (≈ 330 ms on the
mini) instead of warm (≈ 20–30 ms). The page's beat now also carries `acceptedSeq` and the ≤ 16
`outstanding` seqs, the bus reports which seqs are `in_flight` (unanswered, or committed less
than 500 ms ago), and eligibility accepts a standby that has accepted the settled seq and is
still running only actions the channel has not finished either. K3b, D-030 and every constant
are unchanged; a poison action stops the standby's beats, so it is never eligible. Verified by
unit tests (core: eligibility, `in_flight`, promotion mid-action commits the promoted page's own
200 / `currentStep`; web: the beat fields), by the new conformance cases
`recovery/kill-mid-intro-{k2,k1}` (K2/K1 800 ms into the matchup intro: warm, play 200 at
step 0, picture live) and by the new S7a kind `kill-mid-intro` (K2, ×20 in the kit).
Windows/Linux injection stays
pending (D-019). Watch items from the rework D gate: (3) K3b's worst case on the first-beat
allowance path (≈ 2.1 s) is now stated in PLAN §2.13.1 and ADR 0079; (4) `k3b_step`'s
"recovered" wording fixed (`Cleared`, "within its beat deadline again"); (2) rule B not adopted
(ADR 0079); (1) the K2g-static detection tail is unchanged by this card.

**D-027 M2-mini S7a run 20261130T204303Z for ADR 0079: not a pass yet, both gaps on the kit and
harness side** (Aqua, `REFERENCE=1`, kit m1-12-g1801136 = code head 1801136, full S7a;
`docs/spikes/results/*20261130T204303Z*`; card t_4020668f). K1, K2, K2g, K2g-static, K3a, K4 and
cold: 20/20 on the expected path, 0 errors, unchanged from rework D. Detection max / outage p50 /
max (ms): K1 13 / 15 / 22, K2 14 / 17 / 22, K2g 366 / 371 / 382, K2g-static 607 / – / –, K3a
571 / 519 / 585, K4 738 / 690 / 744, cold 11 / 322 / 341. The 600 s static-scene control had 0
recoveries over 35,974 slots. **`kill-mid-intro` (K2 800 ms into the matchup intro) ×20:
verdict FAIL on run 1 only.** Runs 2–20 (19/19) took the warm path with the `play` still pending
at the kill, the standby still before it, the play committed 200 at step 0 and nothing
quarantined; detection max 17 ms, outage p50 20 / p95 27 / max 31 ms, all inside the 500 ms
line. Run 1 never injected: one of the render-subprocess pids the harness listed before the
`play` had already exited when it sent `kill -KILL` about 800 ms later (`kill -KILL <pid>: exit
status: 1`), and the harness stops the run on the first failed signal. The run's engine log was
not kept (the kit deletes its work directory), so whether that pid was a renderer helper
exiting on its own (harness race) or the active page's renderer ending mid-intro (an engine
finding) cannot be told from this run; locally (Mac Studio, 6 series, 12 runs, ps sampled every
25–100 ms) both renderer helpers of each renderer lived as long as their browser and every run
passed. Cases: 20/21 pass, including `recovery/kill-mid-intro-k2` (14 / 20 ms, warm) and
`recovery/kill-mid-intro-k1` (12 / 20 ms, warm); `recovery/k3a-mid-intro` did not run because its
fixture (`tests/conformance/fixtures/long-intro`) is not packaged in the kit. **Still open
(t_4020668f):** package the fixture, make the injection record and survive a vanished pid (and
fail as an engine finding if the active page's renderer ended before the kill), keep the engine
logs, and re-run the mid-intro kinds and cases on the mini. Watch item (1): the K2g-static run-1
tail held at 607 ms (series max 351 → 523 → 571 → 613 → 607; the other 19 runs 262–354 ms), and
the `k2g-gpu-stall-raf-stopped` case read 586 ms (255 → 603 → 548 → 586); still inside the 1 s
line, not log-confirmed for the same reason.

**D-027 M2-mini mid-intro gate 20261201T105125Z for ADR 0079: pass** (Aqua, `REFERENCE=1`, kit
m1-22-g8034648 = head 8034648, `RUN-MID-INTRO-GATE.command`, engine logs kept;
`docs/spikes/results/*20261201T105125Z*`; card t_4020668f; judged from `s7a.json`).
**`kill-mid-intro` (K2 800 ms into the matchup intro) ×20: 20/20 warm, 0 errors, outage p50 19 /
p95 25 / max 32 ms** (line 500), detection max 16 ms; every run had the `play` pending at the
kill, the standby before it, the play committed 200 at step 0, nothing quarantined.
`kill-mid-intro-k1` ×20: 20/20 warm, outage p50 14 / max 25 ms. **`k3a-mid-intro` ×20: 20/20
warm, 0 errors, outage p50 1,496 / max 1,565 ms.** That is D-030's 1 s watch on top of the 500 ms
K3a tick (ADR 0079 × ADR 0067), so the kind now has its own fail line, **2,000 ms** (the K3a
line plus the window, also D-015 Q1's 2 s warm bound; PLAN §2.13.1/§2.13.5, ADR 0079); 20/20 are
within it (the kit predates the line and printed "recorded"). **On-air cost, stated plainly: a
renderer hang while an action is still running (an intro or outro) freezes the picture for
about 1.5 s, not the ≈ 0.5 s of a hang between actions.** A crash in the same intro is
promoted in ≈ 20–30 ms. Cases 21/21, including `recovery/k3a-mid-intro` (fixture now in the
kit). **The 20261130T204303Z run-1 error did not recur:** both listed render helpers were alive
and killed in all 20 runs (`goneAtKill`, `recordsBeforeInjection` empty), and the kept series
log has 20 promotions and 20 harness-caused exits, no cold path. That run kept no log, so its
cause stays unproven; nothing here shows the active page's renderer ending on its own, and the
harness now records a vanished helper and fails the run as an engine finding if it ever does.
The CI macos-x64 double fault (push run 46528163927 attempt 1: `kill-mid-intro-k1` warm, then
K2g on the promoted renderer 858 ms later → cold → 504) did not occur on the mini (no K2g in the
`kill-mid-intro-k1` series log) nor on that job's attempt 2: an x64-runner observation.
**Watch item (1), now log-confirmed:** the K2g-static run-1 tail (619 ms; runs 2–20 264–366
ms; series history 351 → 523 → 571 → 613 → 607 → 619) and the `k2g-gpu-stall-raf-stopped` case
(607 ms; 255 → 603 → 548 → 586 → 607) are D-026's page-load grace: the first `PaintStall` came
1,435 / 1,416 ms after the fresh page's `PageLoaded`, inside the 1,500 ms grace, and was
ignored; the next report ≈ 250 ms later fired K2g. Only a series' first injection (≈ 1.3 s after
the engine start's load) can land there, so it is harness timing, not detector drift.

## M1 progress (not complete)

Task 1 implements the engine library API in `noplayout_core::library::Library`:
`open`, `import_folder`, `import_zip`, and `read_asset`. The engine opens its data directory's
`library/` storage and serves validated snapshots at `/library/<full-sha256>/<asset-path>`.
`PackageVersion::manifest_url()` and `main_url()` return package-relative URLs. This is a Rust
library import API, not a new upload endpoint or UI; M1 task 3 can call it from the dev CLI.

- Vendored EBU schemas, nine examples and Server API YAML at
  `945f8bbcbcba262377544871dd4af62e54de5177`, with original licence and provenance.
- Offline schema validation, real-time requirement, contained main module and local schema
  references; immutable staged folder/ZIP imports. One graphic per import; import individual
  folders from multi-graphic collections. ADR 0060 documents path policy, limits and hashing.
- Real HTTP tests cover manifests, module dependencies, asset MIME types, HEAD, missing files,
  traversal and staging rejection. Import tests validate all nine upstream examples and six
  Basketball graphics. These are import/serving checks, not CEF runtime conformance evidence.

Task 4, part 1 (`noplayout-frames`, spike S8): own 4-slot paint ring over `shm_open`/`mmap`
and pagefile-backed `CreateFileMappingW`, the §5.3 protocol with generation-stamped slot
states, a never-blocking writer, a reader that ignores a dead writer's WRITING slot and resets
READING on respawn, and a name registry the engine sweeps (POSIX objects outlive `kill -9`).
S8 report: `docs/spikes/S8-paint-ring.md` (provisional Mac Studio numbers; iceoryx2 was not
exercised, flagged there for the frontier review).

Task 4, part 2 (renderer): `Configure` over the control socket (proto v2) creates the ring
and a transparent OSR program browser on `/host/renderer.html?channel=…&role=program`;
`on_load_end` injects `{inc, token}` by script (never in the URL), so the page registers as
the authoritative incarnation; `on_paint` copies CEF's BGRA buffer straight into the ring
with `{inc, paint_seq, painted_at}` on the machine-wide monotonic clock
(`noplayout_frames::clock`, also the output epoch now). Mode A runs an elevated begin-frame
thread at `T_k − lead` (every slot active, every 6th standby); mode B sets
`windowless_frame_rate` to `ceil(fps)`/10. Paint probe (E-057) invalidates after 100 ms
without a paint and stamps the ring header. The message loop follows
`on_schedule_message_pump_work`. Audio muted; console messages and
`on_render_process_terminated` go to the engine as events; `ctl hang` busy-loops the page.
Self-test now checks a 1920×1080 paint in the ring; `scripts/dev-smoke-renderer.sh A|B`
drives load/play through a real CEF page (both modes pass on the Mac Studio). Gaps: the
standby slot and promotion are task 8 (`Role` exists, nothing sends it yet); the preview
browser is M3 and the monitor JPEGs come with the M2 monitor taps (`TODO(M3)` in the renderer); M1 uses the external pump on
every OS (`TODO(M2)`); the engine falls back to its own clock when no output process is up
(a deliberate M1 limit, `TODO(M6)` in the engine).

Task 5 (output process, no NDI): `Hello{epoch}` on the shared monotonic clock; an elevated
pacer thread waits for each `T_k` (precise OS timer to −0.5 ms, then spin), skips a slot it
wakes for after `T_k + period/2` (`slots_skipped`, never bursts), takes the newest READY
paint of the active ring with `painted_at ≤ T_k − 1 ms` (mode B: 900-slot hysteresis after a
crossing skip lets a paint up to 1 ms later through), holds the previous paint when none is
newer (`held`), converts once into FILL (straight BGRA) + KEY (8-bit alpha), stamps
`tc(k) = U0 + ⌊k·den·10⁷/num⌋` and offers it to one elevated sender thread per plane through
a one-deep newest-wins lane (`submit_blocked`, `pair_partial` counted exactly when a slot
reaches one plane only). `DumpSink` (`--dump-paints <dir> --frames N [--dump-crop x,y,w,h]`,
or the `NOPLAYOUT_DUMP_*` variables) writes `<plane>/<k>.raw` plus `<plane>.jsonl` with `k`,
`tc`, the paint and `held`, on its own writer thread behind a 16-slot queue so a slow file
system is not read as a stalled sender (Windows CI; ADR 0070 §4). 10 Hz monitor: `SenderStall` (250 ms) / `SenderStuck` (2 s);
pacer: `PaintStall` when a paint probe is 250 ms unanswered (K2g); 1 Hz `OutputStats` to the
engine. The engine sends `Activate{ring, inc, mode}` after `Configure`; the output retries
the open for 2 s while the renderer creates the ring. `fault-inject` feature
(`NOPLAYOUT_FAULT_INJECT=<kind>@<slot>[:<ms>]`): repeat, skip, backwards, key-prev, tear,
tc-bump, block-fill/key (injections 1–6 and 8; 7 is the fixture's). Unit tests drive the
real pacer against an in-process ring. Gaps: the engine only logs `PaintStall`/`SenderStuck`
until the supervisor (task 8) acts on them; the program monitor tap is M2 task 5 (`TODO(M2)`)
and the divergence thread is M6 task 1 (`TODO(M6)`, §2.13.4). On the Mac Studio from a gateway shell the pacer wakes up to 64–81 ms
late and skips most slots: that is the known degraded timer, not reference evidence; timing
runs go through the Terminal `.command` path (task 7) and bind on the M2 mini (D-020).
S2 conversion cost (Mac Studio, provisional): 1080p p50 1.5 ms / p95 2.1 ms, 2160p p50
3.9 ms / p95 4.2 ms (`cargo test --release -p noplayout-output -- --ignored s2_convert`).

Task 6 (oracle + fixtures): `noplayout-oracle` decodes patches A/B, the alpha patch and the
ramp from FILL/KEY planes, whole or cropped (`layout.rs` is the geometry and the reference
encoder; `fixtures/frame-oracle/graphic.mjs` draws the same), and judges a run per §5.5: Δn
classes, tears, key mismatch, unpaired KEY, FILL and KEY timecode steps, unreadable, source
period (0.5 %), step check, lag band (A: P/4, B: 1.25·P̂_src) and the skip rule (B at
fractional rates: ≤ ⌈N/1000⌉+1, each Δn = 2, ≥ 900 apart). Binary: `noplayout-oracle <dump>
--mode A|B [--rate] [--warmup]`, `--print-crops WxH` for the dump crops; it drops the
lead-in before the first readable frame. Unit tests: synthetic round trips (whole, cropped,
a flipped cell → unreadable), the §5.5 model cases in exact integer arithmetic (A 59.94; B
59.94 / 29.97 → 10 skips per 10,000; B 50 / 25 → 0; five phases each) and the two mutations
(10-frame freeze: 10 step errors, 9 Δs ≤ 0, band 165.8 ms; repeat: band 32.3 ms). Dump path:
`noplayout-output` tests run the real pacer, ring, lanes and `DumpSink` on a virtual clock
with a synthetic oracle painter, then the oracle on the dump: clean passes the A row; each of
the eight injections fails with its detector (8 = a `DumpSink` sender blocked 300 ms).
`fixtures/recovery-probe/probe-static` (no timer, no rAF, no time read) and `probe-timed`
(+ deciseconds since load) encode counter, data hash and step; `decode::read_probe` reads
them. `scripts/dev-oracle-run.sh A|B [frames]` runs the frame oracle through the real CEF
renderer and the oracle; on the Mac Studio gateway shell it decodes every frame (0
unreadable, tears, key mismatches, ramp errors) while the timing rows fail on the degraded
timer (not evidence). `scripts/dev-check-fixtures.sh` imports and loads all three fixtures.
Gap closed by task 8 (ADR 0067): a 3 s stuck sink raises `SenderStuck` at 2 s and the engine
recycles the output process; conformance `recovery/output-recycle` runs it from a
`fault-inject` output build.

Task 7 (spikes S1a, S2): `cargo xtask kit` (macOS) builds
`target/kit/noplayout-m1-kit-<target>.tar.gz`: release binaries, the renderer bundle, the host
runtime, the fixtures and one entry point, `m1-timing.command`, for a Mac with no toolchain
(D-020). It writes one `results.json` + `log.txt` per run: machine, session type, a timer probe
(`noplayout-output --bench-timer`), S2 paint-path cost (`--bench-s2`), S1a rows (A/B × 59.94/50,
10 minutes each by default, through the real renderer and the oracle) and process-tree memory at
1 and 2 channels with the Basketball on-air set, plus swap and memory pressure (D-021); earlier
results survive a kit rebuild. Engine and output take `NOPLAYOUT_RATE`. Reports:
`docs/spikes/S1a-paint-pacing.md`, `docs/spikes/S2-paint-path-and-memory.md`; ADR draft
`docs/adr/0061-provisional-drive-mode.md` (provisional macOS mode A; Windows/Linux pending,
D-019). **Binding numbers on the reference M2 mini (2026-11-28, Caleb's Aqua session,
`REFERENCE=1`, `docs/spikes/results/m1-timing-m2mini-20261128T191521Z.json`): S1a FAILS in all
four rows** (lag band 205–240 ms against 4.2–25 ms limits; A: 15–16 held slots, 5–9 tc errors
per ~5 min; B: 214–425 repeat/skip pairs). Lag-band diagnosis in the S1a report: not clock
drift (≤ 40 ppm) and not the oracle; the band is the paint-to-air pipeline depth ratcheting
by whole periods at unpaired holds/skips. **This is the M2 (S1b) gate risk.** Fix proposal for
Caleb/Rayleigh there (pin mode A's pipeline depth per slot, time-constraint threads, B selector);
no threshold was widened. The rows ran ~5 of 10 minutes (a 300 s wait cap, now fixed).
**Fix landed (M2 part D, 2026-11-30; ADR 0085–0087; S1a report "Fix (M2)"):** mode B's
cut-off is phase-locked half a period from the paints (the crossing flap cannot recur; the
900-slot hysteresis is gone), the ring stamp is taken after the copy, begin-frames go first on
the renderer's UI thread, and two gated variants are in for the kit to compare on the mini:
the compositor pin (`NOPLAYOUT_CEF_PIN_FRAMES=1`, Chromium's
`--run-all-compositor-stages-before-draw`, the only place mode A's depth can be pinned: the
ratchet is Blink's main-thread high-latency mode, invisible to arrival times) and the
timing-thread policy (`NOPLAYOUT_RT_POLICY=tc-pacer|tc-both`). Both default off in the bare
parse; since ADR 0109 (post-merge fix-up) the engine sets `tc-pacer` for its children on macOS
arm64 when the knob is absent and the pin on with main-thread animations (D-049, ADR 0113),
CI keeps `qos` / off explicitly. The deterministic selector harness (`noplayout-output/src/select_tests.rs`) reproduces the mini's
B-row flap on the pre-fix rule and passes the §5.5 rows on the new one. **Reference re-run
pending** (`S1A_VARIANTS="qos qos+pin tc-pacer+pin"`, Aqua, `REFERENCE=1`); the defaults move
on that evidence plus an S7a run on the same head. S2 on
the mini: 1080p paint path ≈ 2 ms per slot; memory with the warm standby 1,554 MiB (1 ch) /
2,701 MiB (2 ch) summed RSS, over the proposed budget pending `footprint`, no swap growth,
pressure normal. Open finding for the next M2-mini run: a memory-phase `load` returned 504 (renderer replaced mid-load,
cause unknown; the kit now keeps that engine log, so the next run shows it). Earlier Mac Studio S1a/S2 numbers (Terminal
session, 1 minute per row) stay provisional. No S1a row passes there (one late pacer wake a minute in
every row; mode A a few held slots; mode B 59.94 flaps at the rate crossing). S2: 1080p
copy + convert ≈ 1.2 ms per slot; memory 857 MiB (1 channel) / 1,679 MiB (2 channels, upper
bound), no swap, pressure normal; budget proposed for Caleb in the S2 report. Found and fixed on the way: ring names took the UUIDv7 run id's
time prefix, so two engines started within a minute opened each other's ring. Open
(`TODO(M2)`, before S1b): pacer time-constraint policy (the M2 shows the late wakes: 5–9 tc errors per row) → gated
variant, ADR 0087; B's crossing hysteresis → phase lock, ADR 0086; `footprint` instead of summed RSS; a command sent before the program
page registers is lost (`"result": null`), gated by the supervisor in task 8.

Tasks 9 and 10 (conformance, pixels): `tests/conformance` (`cargo xtask conformance`; see its
README). Locally on macOS arm64 all 16 conformance runs pass: the 9 EBU examples, the 6
Basketball graphics and a `stepCount: -1` fixture. Injected faults are caught: a console
error, a non-200 result and a wrong `currentStep`. The pixel cases pass against the blessed
goldens: the alpha-ramp (16 patches at 17·i ± 1; one golden for every OS, which Linux CI
matches exactly), the per-OS gradient/shape and Basketball goldens, and the scorebug's
40-slot entry sequence (animates, transparent background, antialiased edges). Two repeat
runs were stable: 0 px beyond ±2, except 1 px in the matchup. CI linux (all 16 conformance
runs pass there too) gave the linux-x86_64 goldens. I checked them by eye: clean text, no
missing glyphs. Its shape render differs from macOS only at antialiased geometry edges
(about 2,900 px), so shape goldens are per-OS; colour is compared premultiplied. CI: required
on linux and macos-arm64, informational on windows and macos-x64 (done-when (a) allows
Windows "by CI or `preflight`"). `cargo xtask preflight` runs the same harness as
`cargo xtask conformance --release` and records `cef-conformance` and `pixel-goldens` as
pass/fail with the failing case names; `timing-s1` points to `scripts/m1-timing.command`.
The output gained `NOPLAYOUT_DUMP_AFTER`, a dump start gate.

Renderer recoveries during conformance (D-024, ADR 0066): a case during which the supervisor
recovered the renderer is inconclusive and re-runs once on a fresh engine; two in a row fail;
every re-run is printed and listed in `report.json`. Controls `negative/recovery-once` and
`negative/recovery-twice` prove it on every lane.

**Findings** (C7): every D-024 re-run in the 12 CI runs of PR #2 from 6af3bce to 68e78f1
(55 cases; per-run rows attached to the rework C card), plus the eight rows from b1ea276 …
f2fb5bb listed before (K3a and K2g, the same classes), by cause:

| Lane | Recoveries (cases) | Cause | Status |
|---|---|---|---|
| macos-arm64, macos-x64 | K2g warm/cold (34) | Output pacer 117–240 ms late with hundreds of slots skipped (timer coalescing outside an Aqua session); with the pacer made punctual (ADR 0071) CEF instead stops painting for 350–800 ms: the runner cannot carry the full-rate output and CEF together | C6 lightened the harness (ADR 0070 §1–3); the time-constraint policy made it worse and was reverted (ADR 0071, rejected); D-025 (2) escalation → D-026: page-load grace (ADR 0072). Of 67 false K2g in seven runs, 36 came within 1.5 s of a `PageLoaded` (now ignored); 28 came 2.9–129 s after one (macOS only, renderer painting ~8/s, a gap past 250 ms; not covered) |
| macos-arm64, macos-x64 | K3b cold (2: `l3rd-name`, `weather`) | `weather`: a slow, valid `playAction` (both pages silent about 0.6 s, standby caught up), not host starvation; see "On-air risk (C7)" below. `l3rd-name`: not re-examined | `weather`: fixed by D-030 (K3b ruled at the end of the 1 s window, ADR 0067 amendment) |
| linux | K2g warm (4, pixels `bball-*`) | Standby page load under xvfb: last paint 350 ms ago with the pacer on time (2 ms late) — CEF under xvfb stops painting during a page load | `pending (D-019)` on CI linux, never a pass (ADR 0069, D-025 (1)) |
| windows | K6 output (4, `weather`) | Per-slot file create/write/close of the dump sink inside the sender (Windows real-time scan); one whole-host freeze (witness 482 ms, then 1.5 s) | fixed by ADR 0070 §4 (queued dump sink); the freeze is the host's, counted as a re-run (§5) |
| windows | K6 output (2, `weather`, 5cf8245 push run, twice in a row) | Output and both renderers miss Pongs together, renderer UI threads busy 270–340 ms, witness 1,310 ms late: the Lottie weather graphic in two renderers starves every normal-priority thread, the engine's and the output's control threads too | engine and output in the above-normal class on Windows (ADR 0073) |
| windows | K4 cold (3) | Renderer UI thread busy 450–700 ms inside one CEF pump during a first page load, no host stall nearby | explained, not changed in M1 (threshold is §2.13's; M2 reference run decides) |
| windows | K3a cold (8, mostly PR run 46192121333) | No page beat within 2 s of a new engine's first load; no host stall within ±3 s in the witness | not explained; two cases (`gradient-shape`, `scorebug-sequence`) recovered again on the re-run and failed |
| macos-x64 | K6 output (1, `recovery/basketball-case1-self-run-clock`, 7acf30c push run 46323232928 attempt 1; a recovery case, so a case FAIL rather than a re-run) | Whole-host freeze between the case's two kills: the output unanswered for 646 ms, both renderers without a Pong for 1.06 s at the same instant, killing the output took 410 ms; witness 3 host stalls, longest 594 ms; no K3 record in the case | the host's, not a supervisor fault; the job re-run (attempt 2) passed, 54 ok + 1 `pending (ADR 0077)`, 0 host stalls |

K2g is the output's paint probe unanswered for 250 ms; K3a is no page beat for 500 ms (2 s during
a load); neither threshold changed in rework C. Since D-026 (ADR 0072) the supervisor ignores a
`PaintStall` within 1.5 s of either renderer's `PageLoaded`; a stall that persists is caught by
grace + 250 ms. New CI re-runs are added here as they appear.

**On-air risk (D-026, ADR 0072): K2g is late for 1.5 s after a renderer start.** A real GPU
stall on the active inside the page-load grace (engine start, cold restore, the standby rebuilt
after each promotion) is caught at grace + 250 ms at worst (≈ 1.9 s, past the 1 s K2g line).
M2-mini series 20261129T124331Z: K2g unchanged; K2g-static run 1 at 523 ms is this effect
(log-confirmed). `TODO(M6)`: revisit with the on-air renderer-start cadence.

**D-027 macOS gate for PR #2: M2-mini S7a run 20261129T211205Z, PASS** (Aqua, `REFERENCE=1`,
kit m0-96-g453d481 = code head 453d481, full S7a; `docs/spikes/results/*20261129T211205Z*`).
20/20 runs of every kind on the expected path, 0 errors; 18/18 recovery cases; the 600 s
static-scene control had 0 recoveries over 35,975 slots (8–10 paints/s, no window without a
dumped slot). Detection max / outage p50 / max (ms): K1 14 / 17 / 29, K2 12 / 17 / 25, K2g
370 / 372 / 383, K2g-static 571 / – / –, K3a 585 / 508 / 600, K4 791 / 703 / 813, cold 11 / 313 /
331; every outage is under its line (500 ms K1/K2, 1000 ms the rest). Against 20261128T191521Z:
K4 outage max 780 → 813 ms. **Watch item for M2:** the K2g-static detection tail is growing with
the D-026 grace (series max 351 → 523 → 571 ms; the `k2g-gpu-stall-raf-stopped` case 255 → 603 ms),
still inside the line.

**D-027 macOS gate for PR #2 at rework D: M2-mini S7a run 20261130T132048Z, PASS** (Aqua,
`REFERENCE=1`, kit m0-107-g7acf30c = code head 7acf30c with D-030, full S7a;
`docs/spikes/results/*20261130T132048Z*`). 20/20 runs of every kind on the expected path, 0
errors; 18/18 recovery cases; the 600 s static-scene control had 0 recoveries over 35,960 slots
(8–10 paints/s, no window without a dumped slot). Detection max / outage p50 / max (ms): K1 13 /
17 / 24, K2 13 / 20 / 26, K2g 372 / 372 / 382, K2g-static 613 / – / –, K3a 574 / 511 / 586, K4
771 / 628 / 772, cold 12 / 320 / 345; every outage is under its line (500 ms K1/K2, 1000 ms the
rest). Against 20261129T211205Z: K3a outage max 600 → 586 ms, K4 813 → 772 ms. **Watch items for
M2 (t_aa810f85):** (1) the K2g-static detection tail is still growing with the D-026 grace: series
max 351 → 523 → 571 → **613 ms**, in each of the last three series on run 1, the first stall after
the engine start (the grace effect above; this run's engine logs stayed on the mini, so not
log-confirmed); the other 19 runs 263–352 ms. The `k2g-gpu-stall-raf-stopped` case went
255 → 603 → 548 ms. Still inside the 1 s line. (2) Poison K3b timing: on linux push run
46334792318 (head 76807a3) the poison fixture was ruled K3b at 1,665 ms of active silence, 165 ms
past PLAN §2.13.1's "≤ 1.5 s". K3a itself was first seen late there (~1,564 ms, the fixture's
first-beat allowance, which D-030 did not touch) and K3b followed one 100 ms tick later, as ADR
0067's late-K3a clause specifies. Not a failure; the other 14 conformance artifacts at 7acf30c and
76807a3 ruled it at 1,501–1,600 ms.

**On-air risk (C7, fixed in rework D by D-030): a slow valid action was quarantined.** Three
false `K3b/cold` on macos-x64 `conformance/weather` quarantined a valid `playAction`: b20da57 push
run 46199356952, and twice in the fd24b08 push run 46315978062 (first run and the D-024 re-run on
a fresh engine; the host-stall witness saw 0 late wake-ups). The supervisor's own records at
each verdict:

| Run / engine | Quarantined seq | Standby: page loaded before K3a | applied / synced seq | Standby beat age | Standby control (pong) | Path |
|---|---|---|---|---|---|---|
| 46199356952, first | 51 (`playAction`) | 17.9 s (rebuilt standby) | 50 / 44 | fresh at K3a; 576 ms 0.64 s later | 33 ms | watch, then K3b |
| 46315978062, first | 51 (`playAction`) | 145 s | 50 / 0 | 586 ms at the K3a tick | 28 ms | K3b at once |
| 46315978062, re-run | 2 (`playAction`) | 2.7 s | 1 / 0 | 616 ms at the K3a tick | 17 ms | K3b at once |

In every case the standby was registered, caught up to the action (applied = quarantined − 1),
not in a page load, and no graphic was `Loading` (K3a used the 500 ms line, not 2 s). So the
rework D hypothesis (a standby that had not caught up, or was loading) does not hold, and a
witness of 0 rules out the whole-host freeze inferred here before. What happened instead:
the weather graphic's `playAction` resolves only when its Lottie intro segment ends, so the
action is outstanding on both replicas for the whole intro; about 2 s into the case, each
time, both pages' main threads went silent for roughly 0.55–0.65 s. That is a slow action,
not a hung one: the same code completes it on this runner in 4 of 6 runs, on every other lane,
and locally 7 of 7 (3 normal, 4 on efficiency cores). PLAN §2.13.1's K3b test ("both stopped
after the same last-dispatched `seq`") holds for any two replicas inside a long play, so it
cannot tell slow from hung. The code follows PLAN as written: no code bug found. After the
first quarantine the cold-restored pair went silent again (618 ms) with nothing outstanding
and was recorded as K3a/cold. Which call inside the graphic takes the time is not known: that
needs a profile on the runner.

**Fixed in PR #2 (rework D, D-030, ADR 0067 amendment):** K3b is now ruled at the end of the
1 s window after K3a (the active silent for its beat deadline + 1 s), not as soon as both pages
are stale. The active beating again inside the window is no failure, so the weather lapse
(≈ 0.6 s) ends the watch with no recovery at all; the standby getting past the action, or still
beating at the end, is K3a; both still stopped before it, K3b. Constants are unchanged. Cost: a
real poison is quarantined at 1.5 s of silence (plus up to one 100 ms tick) instead of as early
as 0.5 s, with the output holding the last frame; `recovery/poison-action` still passes on the
same two record lists (ADR 0069). The rework D rule B (count the standby only when caught up
and not loading) was rejected: it changes none of the three verdicts above. What was left, the
standby's eligibility reading `NotReady` for most of any action that resolves at the end of an
animation longer than 500 ms (no warm promotion during long intros and outros), is done in M2
by ADR 0079 (card t_aa810f85; "M2 progress" above).

**Verified in CI at 7acf30c** (PR run 46323237135, push run 46323232928, read per lane from the
step logs and the `conformance-*` artifacts). `conformance/weather` and `recovery/poison-action`
pass on every lane of both runs; the `poison_sequence` unit test passes on every lane. In the
PR run's macos-x64 artifact the weather `playAction` went silent past the 500 ms line again: K3a
opened the watch on that seq and the active beat again 359 ms later, logged as no failure, with
no recovery and no quarantine. The same path closed a 170 ms lapse on macos-arm64 (push run). No
valid action was quarantined in any of the nine conformance artifacts; the only K3b is the
poison fixture's `showMessage`, ruled at 1,521–1,600 ms of silence (the 1.5 s line plus at most
one 100 ms tick), and the only other K3 failover is the `recovery/warm` fixture's K3a/warm. Push
macos-x64 attempt 1 failed once on `recovery/basketball-case1-self-run-clock`, a whole-host
freeze recorded as K6 with no K3 involved (output 646 ms unanswered, both renderers 1.06 s
without a Pong, witness 594 ms); the job re-run passed. macos-arm64 is informational (D-027):
push 1 FAIL `basketball-case5-ticker-dwell` (K2g), PR 55 ok.

**C14, macos-x64 `pixels/bball-matchup`:** 0 px beyond ±2 in 8 of 11 runs, 20 px in 2, 35 px
(budget 32, max diff 11) in one (46204644046). Same runner image (20260824.0482.1, macOS
15.7.9) and CEF build in all of them. All 35 pixels sit on antialiased edges of the golden
(two 2-px clusters along two diagonal edges), none in flat areas: run-to-run antialiasing on
that runner, not a version move. The golden matches the common case, so it is not re-cut; the
budget stays 32 unless Caleb approves an ADR 0064 amendment.

**C5, `recovery/basketball-startclock-warm` clock mismatch:** it came back on macos-arm64
(push runs 46268182150, 46273109866, PR run 46278795413) after the harness went to one engine
at a time, so the earlier inferred cause (reference-engine timing) was wrong. The C5
diagnostics show the active itself +1 to +3 displayed units off *before* the kill and the
promoted standby +3 after it, both pages applying `startClock` within 0.3 ms of the engine's
stamp, and the engine issuing it 0.3 ms after the harness sent it. The slot shows more time
left than expected: an old paint from a starved renderer, on both pages alike. No skew, no
switch-slot sampling. Fix (ADR 0074): every S7a clock sample is judged at its paint's
`paintedAt`, a paint older than 1 s fails as a held page, and the clock origin is the
action's engine slot (`dispatched.slot`, additive in the ctl answer). The ±1-unit window is
unchanged; a failure prints the paint age.

**macos-x64 K2g cases, "no K2g record within 20 s" (ADR 0077):** 14 case failures in 12 of
18 x64 runs of PR #2. In 13 the output kept receiving fresh paints (`paintSeq` +≈170 in 20 s)
after the harness stopped the active renderer's GPU process: Chromium's GPU process fails EGL
initialisation on that runner and the paints don't go through it, so there was no stall to
detect. Those now report `pending (ADR 0077)`; a stall that freezes paints and goes undetected
still fails (the 14th, head 1b9a869, was one, on arm64 too). The macOS K2g gate is the
M2-mini series (D-026, D-027). The injection's new diagnostic shows why: on x64 the stopped
helper runs `--use-gl=disabled` (Chromium gave up on GL after the EGL failures and composites
in software without it).

**macos-arm64 `recovery/basketball-startclock-warm` (9e83bf9 and 453d481, informational lane,
D-027):** the displayed clock is 2–4 tenths behind the reference, already before the kill
(e.g. 50.1 shown vs 49.9 on a 7 ms-old paint), so it is not the warm promotion. Likely the
page sampled the clock well before the paint reached the output on the 3-vCPU runner (the
harness judges at the output's `paintedAt`, ADR 0074). The Mac Studio (×3) and the M2 mini
don't show it. For the M2 hardware run. macos-x64 showed it once too (453d481 PR run, +3
after the warm promotion, within 1 unit before it).

**macos-x64 `recovery/static-scene` K6 (453d481 PR run 46299801515, once):** the output didn't
answer for 1.5 s during a whole-runner freeze: the harness's host-stall witness logged 768 ms
and 1,109 ms late wake-ups in the same 2 s, both renderers missed Pongs for 1.9 s and the
paint stream stopped for 1.25 s. A true detection of a frozen host, not a detector fault; no
threshold changed. Informational lane.

Task 8 (supervisor/recovery): `crates/noplayout-core/src/supervisor.rs` runs an active and a
warm standby renderer and owns the output process. It handles K1, K2, K2g, K3a, K3b (poison
action: quarantined, cold restore without it), K4 (no Pong, or CEF UI-thread latency > 500 ms
from the renderer's ipc-thread probe; proto 3), and K5 stuck / K6 (output recycle on the old
slot phase, the renderers untouched, loop guard 5/15/30 s, red after 3 in 5 min; ADR 0067).
It does warm promotion behind the bus barrier, standby rebuild, cold restore and the §2.13.1
loop guard (same failure within 10 s → cold 2/5/10 s → red). The fidelity record, standby
eligibility and per-timer flags (E-052, E-058, ADR 0065) gate promotion and are in
`/api/v1/health`. CI checks it functionally (`cargo xtask conformance recovery`): warm K1,
K3a and K4 (UI latency), loop guard to cold, cold without a standby, K3b poison action, and
K6 kill / K5 stuck output recycles. The graphic stays loaded through all of them. See
`docs/spikes/S7a-recovery.md`. The S7a paint-level harness (`noplayout-conformance s7a`, in
the kit's `m1-timing.command`) times K1, K2, K2g (rAF advancing and stopped), K3a, K4 and the
cold path from injection to the first correct, 2 s-stable output slot; its functional cases
(K2/K2g injection, kill → rebuild → second kill N1 cases 1–3 and 5–8, `addPoints` ×257 and
`startClock` against Basketball reference crops, the probe declaration cases and negative
control, the static-scene control) run in CI with no timing asserted. **The binding S7a run on
the reference M2 mini passes** (2026-11-28, Aqua, `REFERENCE=1`): 20/20 per kind, all warm,
K1 max 19 ms (≤ 500), K3a max 594 ms and K4 max 780 ms (≤ 1,000), K2 max 28, K2g max 381,
cold p50 314 / max 351 ms; all 16 functional cases and the 600 s static-scene control (no
false `PaintStall`) pass. Mac Studio numbers are provisional. CI macos-arm64 still raises
false K2g recoveries on starved runners. A host-stall exemption was tried and rejected
because it hid real GPU stalls (ADR 0068 §5); those re-runs are counted per D-024. TODO(M3):
what a second *rendering* page shows in case 8 (M1 has no capture for it; the web outputs
check it, ADR 0070). Cases 6 and 7 assert the second kill's path: cold inside the loop guard,
warm past it (ADR 0070). Windows
injection and timing: pending (D-019). TODO(M2): K5 against `NdiSink` (S7b).
**K2g on CI linux: pending (D-019), decided in D-025 (1), ADR 0069.** The harness stops the
GPU process hosting `VizCompositorThread` and the picture freezes, but every 100 ms probe
invalidate is still answered with an `OnPaint` of the cached frame (about 33 ms, renderer
stats): CEF's software OSR path on linux (xvfb, llvmpipe) repaints without the GPU process, so
E-057's paint probe cannot see a GPU stall there. On linux `recovery/k2g-*` print
`pending (D-019): CEF software OSR answers the paint probe from its cached frame (STATUS.md)`
and are listed under `pending` in report.json, never counted as passed. A real-GPU Linux K2g
check joins the post-air Linux gate. On linux `recovery/poison-action` may record a warm
K2g/K3a before the K3b (paints stop before beats); the harness accepts that sequence only when
the K3b fails the promoted copy (ADR 0069 §2).
**macos-arm64 CI false K2g (D-027: that lane's conformance is informational).** The 3-vCPU
runner starves and K2g fires with no injection. Caleb made the lane's conformance step
informational (D-027, ADR 0076; build, fmt, clippy, tests and self-test stay required); the macOS
recovery gate is an M2-mini S7a run in the PR before each merge touching renderer, host or
recovery code. Before D-027 it was required (D-025 (2), D-026). The harness runs one engine
at a time (ADR 0070); the page-load grace (ADR 0072) removes the K2g that follow a page load.
Measured at the heads since ADR 0073 (33c4f0e…7591fc1): the arm64 conformance step failed in
7 of 8 runs. Of the 15 FAILs, 5 were C5 (`startclock-warm`) or the K5 harness wait, both fixed
(none at 7591fc1). The other 10 are starvation: renderer recoveries on a run with no injection
(K2g, cold or warm, far from any page load) in `headline`, `scoreboard` ×3, `bball-matchup` ×2,
`weather` ×2, plus one `addpoints-257-cold` 504 and one `static-scene` second without a paint.
At 7591fc1 both arm64 runs still failed on those (scoreboard, weather, bball-matchup). The Mac
Studio passes 55/55 three times in a row and the M2 mini's S7a K2g series
is unchanged. Decision for Caleb on rework C (C6 rule): a larger runner, or that lane's
conformance informational with the mini series as the macOS gate. Caleb chose the second
(D-027, ADR 0076).

**Windows false K3a/K4 at engine start: start-up bound (D-028, ADR 0075).** On
`recovery/static-scene` the first active page's CEF start keeps its UI thread busy 540–640 ms
before the first `PageLoaded`: K4 (UI-thread latency > 500 ms, 1.1 s after configure) or K3a
(no first beat 2 s after configure). The cold restore only restarts the same load. Across the
kept CI logs of 16 PR #2 runs, 47 such start-up K4/K3a hit a renderer before its first load
(44 on windows). Since ADR 0075, until the active's first `PageLoaded` those two tests are
replaced by a 5 s bound from configure (K4 if the UI thread is still blocked, else K3a); after
the load nothing changes. **On-air cost (`TODO(M6)` to re-measure on air hardware):** a
renderer that hangs during its own start is caught at 5 s instead of 1–2 s; it is not on air
yet in either case (the output holds the last frame).

M1 stays open. Windows/Linux timing gates remain pending per D-019. The macOS reference
numbers above come from the M2 mini: S7a passes; S1a fails at run 1–2 and at run 3 is partial
(D-038) for mode A at 59.94 and a pass for A 50 `tc-pacer+pin` (M2 section above, ADR 0104).

Licence gate: the pinned `jsonschema` dependency brings `borrow-or-share` (MIT-0); `deny.toml`
allows MIT-0 (permissive, no attribution clause). The upstream examples keep their bundled
dependency notices (including GSAP's standard-licence header); EBU's MIT notice does not
override those notices.

Task 2 (`web/host`): `HostRuntime` per §2.5/§4.3: load gating (O5), ordered non-awaited starts
(O8), 10 s/5 s timeouts, generation-isolated results with `seq`, `currentStep`/`stepCount: -1`
semantics, cue slots, 100 ms `Beat{n, rafCount, lagMs, lastAppliedSeq}`, `TimeSync` clock
estimate, snapshot/journal replay with original `ts`, quiescent `v_noplayout` checkpoints.
Built to `dist/host/{renderer.html,ograf-host.js}`; vitest runs it against misbehaving fake
graphics (never-resolving load, throws, out-of-order resolution). Not yet in it: the test-build
frame-oracle overlay (task 6; it serves the receiver-side oracle, `TODO(M2)`, §7 M2 task 7), fill/key presentation (M3).

Task 3 (`noplayout_core::hostbus`, `time`, `ctl`): one actor per channel owns the sequenced
state. Every `Action` carries `ts{utcUs, mono}` from one engine `TimeSource` (non-stepping UTC);
the journal (§2.13.2) is uncapped, appended to `shows/dev.onair.jsonl` (flush per line, fsync
debounced 200 ms; reader tolerates a torn last line). Registration (§2.14): program pages need
loopback + live incarnation + constant-time token match + single use (else 4403), superseded
incarnations get 4410 and a kill event; mirror roles register freely (access scope is §2.12,
M3). Snapshot at `S` and subscription from `S + 1` happen in one actor step; results commit
in seq order per instance, standby results are held and taken at promotion (barrier `B`) and
pruned as the active commits, mirror disagreements count as `mirror_divergence`, stale
generations are dropped. Replay results (snapshot journal or checkpoint tail, flagged by the
page or known to the engine by its snapshot cut) never commit; a status-class mismatch with the
committed result counts as `replay_divergence` (Health `supervisor.bus`). An authoritative
renderer lost without a promotion, or a page that misses its deadline (load 12 s, others 7 s),
commits `504 "renderer lost before result"` in seq order; commands issued before the active
page registers reach it live after its snapshot (ADR 0062). `TimeSync`
every 5 s; quiescent checkpoint results trim the snapshot journal to the tail. The engine serves
`/ws/host/<channel>` and `/host/*` (built `web/host`). Dev CLI: `NOPLAYOUT_UI_TOKEN=… noplayout-engine
ctl import|load|play|update|stop|custom|dispose|kill-renderer|hang|inspect` over the loopback
token route. Every action's `ts.slot` is `{k, epoch}` from the output process's `Hello` (the
first slot whose deadline is after issue); when no output process is up (it failed to start)
actions carry no `ts.slot`. Gaps:
`hang` busy-loops the program page (K3a) and `hang-ui` blocks the CEF UI thread (K4); the
dev show path stood in for M4's show files until M4-D1 moved the journal per show.

Deliberate task-1 boundaries: engine-owned storage must not be edited externally; no global
concurrent-request memory cap, package GC, crash-left staging cleanup or power-loss durability
claim. No import UI or upload API in this slice. See ADR 0060 for the filesystem threat boundary.

## M0 "Done when"

| Item | State |
|---|---|
| Four CI lanes green on the M0 commit | see the M0 PR's checks (lanes: linux, windows, macos-arm64, macos-x64, plus cargo-deny) |
| macOS arm64 desktop: `cargo xtask run` shows "Engine: running" + the renderer's CEF version | run verified on a real Mac (health API read back `Renderer: CEF 156.0.31 OK`); **screenshot pending Caleb**: a headless agent session has no Screen Recording permission |
| Windows 11 x64 desktop screenshot | **pending, before first Windows deployment** (D-017); steps below |
| Linux x86_64 desktop screenshot | **pending, before first Linux deployment** (D-017); steps below |
| macOS x86_64 | proven by its CI lane running `cargo xtask self-test --release` headlessly |

### Desktop check (any OS)

```sh
git clone https://github.com/furrymayo/noPlayout && cd noPlayout
cargo xtask cef     # once: fetch the pinned CEF into target/cef (~300 MB)
cargo xtask run     # opens the noPlayout window
```

Expected window text: **Engine: running · Renderer: CEF 156.0.31 OK**. Take a screenshot of the
window and attach it to the M0 PR. Close the window to stop the engine.
Linux needs the Tauri v2 packages listed in README.md; Windows needs the MSVC build tools.

## What works (M0)

- `noplayout-engine`: single-instance lock on the data directory, rolling daily logs (14 kept),
  `GET /api/v1/health` on 127.0.0.1:8686, token-gated `POST /api/v1/internal/shutdown`, a child
  supervisor for one output process and one renderer, `--self-test`, clean stop on Ctrl+C/SIGTERM.
- `noplayout-renderer`: CEF 156.0.31 offscreen browser on `about:blank`, `Hello{cef_version}` over
  the local socket, Ping/Pong with a paint count, clean exit on `Shutdown`, exits when the engine
  goes away. macOS dev bundle via `cargo xtask bundle` (spike S5: works from the workspace).
- `noplayout-output`: `Hello{epoch}`, Ping/Pong, exits on `Shutdown` or when the engine goes away.
- `noplayout-app`: Tauri v2 window that attaches to a running engine or starts one, and stops it on
  exit only if it started it.
- `xtask`: `cef`, `web`, `bundle`, `self-test`, `run`, `preflight`, `licences`.
- Fixtures: Basketball OGraf package (byte-identical, D-014) and the OES corpus (D-013).

## M2 part A: pixels, NDI crate, output-process NDI lanes and monitor tap (t_2d28b380 worker A)

`noplayout-pixels`: the one conversion per slot for all four M2-D1 rows through a 64 KiB
`[a][c]` LUT (exhaustive tests; the premul → straight → re-premul round trip is exact for every
valid pair), the KEY expansion for the wire, `derive` between rows, and the monitor helper
(checkerboard composite, bilinear downscale, JPEG; ADR 0080). `cargo bench -p noplayout-pixels`
(ADR 0081): 1080p FillAlpha+Unshaped 1.28 ms, FillKey+Unshaped 1.42 ms, Shaped rows 0.15 /
0.61 ms, KEY expansion 0.09 ms, monitor 2.2 ms (Apple Silicon, p50, release); one thread at
1080p, two above. `noplayout-ndi` (ADR 0082, 0083): `NdiApi`/`Runtime`/`Sender` traits, the
grafton-ndi 3.0.0 implementation with the searched list, install URL and in-process retry
(M2-D4), the macOS `/usr/local/lib/libndi.dylib` fallback, a minimal receiver, and a loopback
test that passes on the M2 mini (NDI 6.3.2.0: 120/120 frames on Fill+Alpha, FILL and KEY, exact
timecode and metadata, colour within the codec's error, ADR 0084). `noplayout-output`:
`NdiSink` lanes beside the dump lanes, replaced whole by `ConfigureOutput`, `Event::NdiRuntime`
at start / on enabling NDI / on `NdiCheckAgain`, `OutputStats.ndi` per sender, K5 unchanged
(NDI lanes named by source), the program monitor tap on `NOPLAYOUT_MONITOR_NAME` under credits;
all tested on the fake sender and a local listener. Deliberate limits:

- A dump running beside an NDI output of a *different* row costs a second conversion per slot
  (CI only; production has one row). Not a `TODO`: it is the design (ADR 0082).
- `NOPLAYOUT_FAULT_INJECT=block-key@…` with a dump beside NDI fires on whichever KEY lane
  reaches the slot first; S7b runs NDI without a dump, where it blocks the NDI KEY lane
  (tested with the `fault-inject` feature).
- The receiver-side oracle harness, the test pattern, health JSON, `/ws/monitor` and the UI are
  other M2 workers' (parts B/C); the preview tap is M3 (`TODO(M3)` in the renderer).

## M0 limits (deliberate; each has a `TODO(<milestone>)` in the code)

- Renderer message pump runs at a fixed cadence; the scheduled pump tied to output-clock drive modes
  is M1.
- CEF sandbox is on for macOS only; Windows (bootstrap executable) and Linux (SUID helper) are M6
  packaging work.
- Renderer: no host protocol pages, paint ring, drive modes or standby rate yet (M1).
- Output: no channel clock or ring reader (M1), no NDI (M2).
- Supervisor: 1 s heartbeat and a single launch; the full supervisor (100 ms heartbeat, failure
  kinds, restart, orphan handling) is M6 (PLAN §2.13).
- App: fixed port 8686, placeholder UI; settings, Output Setup and the real UI (Usopp's mockups) are
  M4.
- Preflight: only the CEF self-test runs; conformance, pixel goldens and S1 timing are M1, NDI
  loopback M2.
- Windows CI runs the CEF self-test but doesn't gate on it until S4/R13 (PLAN §8.1).

## Skeleton crates

`noplayout-datasource` + `noplayout-capture` (M4.5),
`noplayout-decoder-oes` (M4.5; must pass `fixtures/oes/` byte for byte). (`noplayout-pixels`
and `noplayout-ndi` are implemented in M2 part A, above.)

## CI and billing

Public repo, GitHub-hosted runners (PLAN §8.1). **Actions runs:** the first push (2026-11-27) ran
every job with no billing refusal, so the account's private-repo payment problem does not reach
this public repo. The final lane results are on the M0 PR's checks.

What the first CI rounds found (fixed in M0):
- Windows file locks are mandatory, so the lock holder's pid/port now lives in `engine.holder`
  beside `engine.lock`.
- Windows checks text out as CRLF; `.gitattributes` makes text LF everywhere (fixtures excluded).
- cef-dll-sys 156.7.0 copies the CEF runtime into `<profile>/build/` instead of next to the
  binaries with this Cargo's build-dir layout; `cargo xtask bundle` now places it on Linux and
  Windows itself (and the Linux renderer carries `RUNPATH $ORIGIN`). Worth reporting upstream.
