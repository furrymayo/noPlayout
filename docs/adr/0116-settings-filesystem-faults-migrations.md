# 0116. Settings filesystem, rename commit point, fault injection and migrations

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-05
- **Deciders:** franky (M4 package A, card t_5257ea50; integrating card t_d0d66944)
- **Related:** PLAN §2.11, §7 M4 task 1; E-020/E-050/E-054; ADR 0115

## Context

The settings transaction must define the API view, running resources, files and next-start result
for failures both before and after saving. A mock that just fails an arbitrary write cannot prove
the power-loss distinction. Last-good must mean successfully applied, not just successfully parsed.

## Decision

### File operations and commit

`SettingsFs` separates exclusive temp creation, write, file sync, rename, directory sync, read,
remove, list and mkdir. `RealFs` uses same-directory UUIDv7-named temp files, Unix mode 0600,
write-all and file `sync_all`, replacement rename, then directory `sync_all` on Unix. The store
runs synchronous file operations on its blocking actor worker. Abandoned files matching only the
known settings temp basenames plus a valid UUID are cleaned on startup; under `rejected/` and
`backups/`, where every file is the store's, any `*.tmp-<uuid>` is swept. Unrelated files stay.

**Windows source check:** Rust 1.100.0's `library/std/src/sys/fs/windows.rs::rename` initially calls
`MoveFileExW` with `MOVEFILE_REPLACE_EXISTING`, not `MOVEFILE_WRITE_THROUGH` (and has a separate
access-denied fallback). Therefore this implementation does not assume std supplies durability:
it calls the kernel32 function explicitly with REPLACE_EXISTING | WRITE_THROUGH, using checked,
NUL-terminated UTF-16 paths. Directory sync is a no-op there because the rename requests
WRITE_THROUGH. No crate or dependency pin is added. Cross-clippy checks this code; native Windows
execution and actual storage power-loss behaviour are not claimed by that evidence.

`atomic_write` returns `WriteError {committed, source}`: false if create/write/file-sync/rename
failed, true only if the target rename succeeded and the following directory sync failed. Before
rename the temp is removed on error. This distinction is the single E-054 commit rule, not an
inference from whether the final file happens to exist.

Pending stores the candidate, candidate revision and SHA-256 of the exact pretty-JSON bytes used
for the final file. Validate and plan precede the pending write. Resource leases apply in order.
Any pre-commit failure undoes them in reverse, retains the old document/revision and archives the
pending candidate under `rejected/` with a separate `.reason.txt`. Reasons name the failed action;
failed undos add their own reasons. Degraded errors never contain a false claim that rollback
succeeded. The reason is persisted before the original is moved, so a failed archive does not
silently destroy the candidate. Filesystem errors are logged with context, not returned raw.

After the `settings.json` rename the new document/revision is published and the settings event is
emitted; no subsequent failure rolls resources back. Last-good is then written and pending removed.

- A failed directory sync returns success plus `dirFsync` warning. **Do not write last-good or
  delete pending on this path:** their directory sync could accidentally make the rename durable
  and destroy the intended power-cut evidence. Retry every five seconds; after confirmation,
  complete last-good and cleanup. A subsequent PUT first attempts confirmation and refuses to
  begin another transaction if it remains unconfirmed.
- A failed last-good write returns success plus `lastGood` warning. Repair happens at the next
  successful commit or startup apply, not an unbounded immediate retry loop.
- A failed pending deletion returns success and logs the failure. Its hash identifies the
  committed leftover on restart even if deletion itself was lost to a power cut.

### Startup and migrations

Reconcile pending against the exact current settings bytes first: equal hash means committed
cleanup; unequal or unreadable pending document means interrupted apply and is rejected. A normal
process crash after the settings rename therefore starts the new settings and repairs last-good;
a power cut that discards an unconfirmed rename starts the old settings and rejects the candidate.

Current-version files are parsed, validated and applied before last-good is updated. A corrupt or
invalid settings file is kept byte-for-byte in rejected storage, and the supported last-good path
is tried, then defaults. A resource failure (a renderer that did not start, a taken NDI name or
port) is not a corrupt file: `rejected/` is for parse/validation failures only. The operator's
`settings.json` stays in place, neither moved nor overwritten; status records `Rejected { file:
"settings.json", reason }` with the failed action named; the last-good and default fallbacks run
in memory (no pending or settings write) and last-good still records what actually ran; the next
start tries the operator's file again. When `rejected/` (or `backups/`) itself cannot be written,
startup continues the same way: the archive failure is logged, the status entry says the file
could not be moved aside, and the fallbacks run in memory. A clean profile creates settings and
last-good only after its resources work. Startup returns an error only when no candidate yields a
usable configuration (today: a port every candidate shares is held by another program), rather
than claiming a successful parse is success.

Migrations are a table of `(from_version, fn(Value) -> Result<Value,String>)`. The **production
migration table is empty** because v1 is the first format. The old-version fault rows use a
**test-only synthetic v0→v1 function**, not a claim to support a historical released v0 file.
Every step must advance exactly one version. Original bytes are durably copied to
`backups/settings.v<N>.<utc>-<uuid>.json` before invoking migration code. UTC suffixes use epoch
microseconds; the UUID prevents collisions. Migration validation/apply failure preserves both the
backup and original settings, while the running configuration comes from last-good/defaults.

A future schema version is never rewritten implicitly: load supported last-good (migrating if
needed) or defaults and expose the newer-version hold. PUT refuses while held; edits remain in
the caller until explicit replace-newer. That action uses If-Match, durably backs up the untouched
future file, then uses the normal transaction. A failed replacement keeps the hold. Last-good
continues to describe the supported resources actually applied, not the future document.

### Fault model and tests

`FaultFs` is **cfg(test)** only, not a shipping feature. It records operation/path order and can
fail a selected matching operation (optionally after a chosen number of matches), panic after an
operation to model process death, or simulate power loss by discarding directory entries whose
renames were not followed by a directory sync. The simulated process-crash tests use a fresh
actor/resources for restart; the panicked actor's last published snapshot is only a pre-death
observation, not a claim a dead process answers HTTP.

The named matrix tests cover every PLAN M4 task-1 row: corruption, invalid values, both migration
outcomes, future versions and replacement, first startup, both crash cuts, concurrent writers,
partial channel application, taken HTTP port, Unix read-only profile, pending failures, all three
pre-commit final-save faults, directory-sync retry, last-good failure, pending-delete leftover,
power loss and failed rollback. Each checks the HTTP document/revision, running resources,
relevant disk contents and a fresh store's loaded document. Channel transaction tests use a fake
ChannelOps; binding/rollback/retirement use real sockets; permission failure uses RealFs on Unix.
Additional tests guard startup-apply failure, partial internal restoration, validation, plan
diffing, field-error paths, opaque round-trip and the access gate. This is deterministic control
and persistence evidence, not CEF/NDI timing or physical-storage durability certification.

## Consequences

The apply transaction has one irreversible point and precise recovery outcomes. Backend authors
must report actual remaining resources after a failed restoration. No journals, show persistence,
data-source migration, engine startup wiring or deployment is introduced by this package.

## Alternatives considered

Using only std rename on Windows would omit the requested WRITE_THROUGH flag. Treating every
post-apply error as rollback would contradict a completed settings rename. Updating last-good
when parsing, or writing it after an unconfirmed commit, would erase the distinction the recovery
matrix is meant to prove.
