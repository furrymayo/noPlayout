# 0122. Show service: files, autosave, app state, per-show on-air journal, restore offer

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-06
- **Deciders:** franky (card t_d0d66944, M4 package D1; decisions written in the package brief)
- **Related:** PLAN §2.6, §2.11 (atomic writes, "Other persistence"), §2.13.2–§2.13.3, §7 M4 tasks 2 and 7; ADR 0044, 0062, 0108, 0116 (the fs layer), 0117, 0118, 0121 §3, 0123; UI.md rev 4 §2.6, §4 (General, Storage), §6; D-005, D-007, D-031; round-1 review R2-7, R2-12, R3-9

## Context

M4-B built the pure show model (ADR 0117/0118) with persistence left to a later package. The
host bus (M1/M4-C0) journals every live instance to one engine-global `shows/dev.onair.jsonl`
and the §2.13.3 cold-start restore prompt had no owner. The settings store's `fs` layer
(ADR 0116) is the one atomic-write home for engine files. The round-1 review asked for size
caps on whole-show input (R2-7), for the layer-999 `TODO` to be closed once the actor wired the
model (R2-12), and warned that a clean engine stop resolves in-flight actions as 504 in the
journal (R3-9).

## Decision

1. **One actor.** `playout::Playout` is one actor per engine. It owns the open show
   (`show::Rundown`), the show files, the per-channel playout state and the event stream.
   `PlayoutHandle` (cheap to clone) is the only API for show edits and playout ops; package E
   maps HTTP, RossTalk and Tauri onto it. Every method returns `Result<_, PlayoutError>`;
   `PlayoutError` carries a `kind` (`NotFound`, `Conflict`, `Invalid`, `NotOnAir`, `Held`,
   `Busy`, `Failed`) and a plain message in UI.md's words (words UI.md lacks are single
   constants marked `// WORDING`), so E maps kind → status without string matching. The actor
   serializes edits and ops. It awaits host-bus *dispatch* only (`ChannelHandle::command`
   returns once the bus queued the action, within a 5 s timeout, "The channel didn't answer");
   it never awaits a page result or a channel lifecycle op in its loop: a relay task per
   dispatched action awaits the `PageResult` and posts `ResultArrived` back. Methods whose
   caller wants the page's result return the `Dispatched` plus a result receiver (E decides
   whether to await it, with a timeout). Show-file reads and the shutdown/switch flush run on
   blocking threads and are awaited inline, because a show switch requires empty air (§3) and
   nothing else is served meanwhile; the autosave write posts `SaveDone` back instead.
2. **Show files.** `<data>/shows/<show-uuid>.show.json`, pretty JSON, written only through
   `settings::fs::atomic_write` (temp + fsync + rename + directory fsync; `FaultFs` in tests).
   **Autosave:** 1 s after the last committed edit (debounced), plus a flush on show switch and
   on engine shutdown. A failed save keeps the in-memory show, retries every 5 s, sets Health
   `playout.autosave = {state: failing, reason}` and emits an `Autosave` event; no edit is lost
   and no I/O text reaches the operator. **Caps** (R2-7, `show::limits`) at load and for any
   whole-show input: file ≤ 16 MiB (checked before parsing), ≤ 5,000 items, ≤ 200 groups, each
   item's `data` ≤ 256 KiB serialized; refusals are plain messages, never serde text (the
   detail goes to the log). Show ops: `list`, `new(name)`, `open(id)`, `save_as(name)` (new
   uuid, copy, no `onAir`), `rename(name)` (an ordinary undoable edit). `<data>/app-state.json`
   `{schemaVersion: 1, lastShowId}` (atomic write) is updated on open/new/save-as. At start:
   with settings `ui.openLastShow` and a file that opens, that show opens; otherwise, or on a
   refused file, a new empty show named "Untitled show" opens and is saved at once, and Health
   `playout.refusedShowFile = {file, reason}` names the refused file (file name only) with a
   plain reason. A refused show file is never overwritten or deleted; the next start tries it
   again. The file's `id` must match its name. `list` skips unreadable or foreign files with a
   log line and never deletes them.
3. **Opening another show while anything is on air** (any channel, any layer except the
   reserved test-pattern layer 999; preloads do not count) is refused with kind `Conflict`,
   "Clear the graphics on air before opening another show." A switch disposes the old show's
   preloads (hidden cue slots; the outputs are untouched) and resets selection, pending and
   live-update state.
4. **On-air journal per show.** The host-bus `OnAirLog` moves from `shows/dev.onair.jsonl` to
   `shows/<open-show-uuid>.onair.jsonl`. `HostBus::set_onair_log(Option<OnAirLog>)` applies the
   log through every channel actor's mailbox and to channels added later. Because a switch
   requires empty air (§3), swapping the log never splits an instance's journal. The show's
   `onAir` block (outside undo history, `Rundown::store_on_air`) is `{"journal":
   "<uuid>.onair.jsonl"}`, written by the service. Each `Load` dispatched for a rundown item
   carries a `LoadOrigin {itemId, takeId, name}` (PLAN §2.7 `Instance.itemId`), journalled with
   the `Load` record and carried in the `LayersView`, so a cold start can name the item.
5. **Restore offer (cold start).** After the last show opens, the service `onair::read`s its
   journal. Preloads (`cued`) and the test pattern (layer 999) are not offered; their records
   end with `Dispose` records. If live instances remain, the engine does not replay them: it
   holds a `RestoreOffer` (per channel in id order: `running`, a plain note when not, and per
   instance layer, label "10 Scorebug" from the load's origin or "API: <graphic name>",
   item id and Take ID when present, the current step derived from the committed `playAction`
   / `stopAction` results in seq order) exposed by `PlayoutHandle::restore_offer()` and
   resolved by `restore(accept)`. Accept = `ChannelHandle::seed` on every running channel: the
   channel state rebuilds each instance with its journal (results included; recovery metadata
   from the library as for a load), advances `last_seq` and the generation counter past the
   records, retires anything already holding a seeded layer, and feeds every registered page a
   fresh `Snapshot` (the page runtime's `snapshot()` retires and rebuilds, the same cold-restore
   procedure as after a renderer failure, §2.13.3); their results for seeded seqs are replay,
   never committed. Graphics come back on their steps with data changed by actions
   (`addPoints`) intact, because the journal is replayed. A `504` recorded at a clean engine
   stop (R3-9) stays in the journal and is replayed. Decline ("Start clear") appends `Dispose`
   records for every live instance. Channels in the journal that are not running are listed
   with "Channel N isn't running, so its graphics can't come back." and skipped on either
   answer, their records ended, so the offer does not recur for them. Until resolved, playout
   ops are refused with kind `Busy` "Answer the restore prompt first."; show edits are allowed
   (UI.md §2.6). Killing only the app never creates an offer: the engine kept running and
   `restore_offer()` answers `None`.
6. **Health.** The `playout` block: open show id and name, autosave state and reason,
   `restoreOfferPending`, the refused show file, every on-air instance's journal length with
   the §2.13.2 warning above 50,000 entries ("Restoring Scorebug after a crash would take about
   9 s", using a provisional 5,500 entries/s until S7 measures it, `TODO(M6)`), and the last 20
   unknown Take IDs asked for (UI.md §2.7). Recovery presentation stays the supervisor's.

## Round-2 review amendments (2026-12-06, report `review-r2/report-d1-playout.md`)

- **Caps at the edit boundary (finding 2).** `show::limits::check_edit` validates every edit
  that can grow the show (`Add`, `Insert`, `Paste`, `Import`, `Duplicate`, `AddGroup`,
  `SetData`, `PatchData`, the discard revert) against the same caps before it is applied;
  refusals are kind `Invalid` with the limit's text. The engine never writes a file it would
  refuse at load; a test applies max-size edits, flushes, restarts and reopens the show.
- **Size before read (finding 10).** `SettingsFs::len` (RealFs, FaultFs) gives the file size;
  the 16 MiB cap is refused before `read`.
- **One write at a time (findings 5, 7).** Each write carries a token; `SaveDone` for another
  token is ignored. A save that is due while one is in flight arms nothing (the landing write
  re-arms the debounce when the revision moved), so the loop never spins. `flush` waits for the
  in-flight write, then writes again only if there is anything unsaved.
- **Journal writer joined (finding 9).** `PlayoutHandle::shutdown` returns the writer thread;
  the engine joins it with a 2 s bound after the channels stop, so the final records (the
  504s of a clean stop, R3-9) reach the disk.
- **Journal read before the bus writes to it (findings 11, 13).** `install` reads the show's
  journal, then points the bus at it. At start the live records become the offer; when a
  non-fresh show is opened later (air is empty by §3) they are stale and are ended with
  `Dispose` records and a log line, so they never resurface as an offer.
- **Restore attempts every channel (finding 6).** A channel that cannot be seeded is listed in
  `RestoreOutcome.failed` with a plain note; its records stay live for the next start; the
  event is emitted; `Err` only when nothing could be seeded.

## Consequences and verification

- Show state survives an engine kill within the autosave debounce plus the journal's 200 ms
  fsync; a mid-game crash is one Enter from air again (D-007).
- Tests (real bus actors with a fake page, real files via the fs layer, `FaultFs` for faults,
  paused tokio time for the timers): autosave debounce and one write per burst, failing save
  reported and retried with the edit kept, shutdown flush and reopen, refused file → Untitled
  with Health and the file untouched, caps at open, switch refused on air, journal swap writes
  to the new show's file, cold start offer contents, accept → steps and `addPoints` data back
  on the pages and the bus, decline → journal reads empty, stopped channel listed and skipped,
  app-only reattach sees no offer.
- The engine binary starts the service after the settings startup (channels are up, so the
  offer can tell running channels from stopped ones), follows `ui.*` settings events, and
  flushes the show before the channels stop. Handing the handle to the HTTP state is E's
  (`TODO(M4-E)`).

## Alternatives considered

- Replaying the journal at start without asking: rejected by UI.md §2.6 / D-007 (Restore is a
  prompt with Enter as the default).
- Restarting the renderers to rebuild pages after accept: the page runtime already rebuilds
  from any `Snapshot`, so a resync message does the same without process churn or a blank.
- Keeping one engine-global journal: a show switch would mix two shows' instances in one file.
