# 0158. Export transaction: embedded runtime, bounded font permission reader and publish through the library

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-13
- **Deciders:** franky (card t_832ef315, package E)
- **Related:** ADRs 0143, 0144, 0147, 0150, 0155; Robin's fonts/OGraf report (2026-12-08);
  D-014 (fixtures byte-identical), D-063

## Context

A Designed document becomes a playable graphic only as an immutable OGraf package. ADR 0147
fixed the shape (manifest, `graphic.mjs`, `noplayout.designed.json`, assets, fonts, thumbnail),
the fail-closed checklist and the font policy; this slice implements them without a second
schema validator, a second renderer or a font parser dependency.

## Decision

1. One runtime artifact. `build.rs` embeds `web/dist/designed/runtime.mjs` only when
   `runtime.sources.json` matches the artifact and every declared source byte-for-byte;
   otherwise it embeds an explicit `UNAVAILABLE` sentinel. `editor::runtime` reports that state
   and export refuses it; integrity is not playability (a fresh A0 stub still throws
   `TODO(M5-R)`). Tests inject a playable artifact; nothing in the build falls back silently.
2. Pure build, single publish path. `editor::package::build` turns a validated document, the
   runtime, a thumbnail PNG and content-addressed asset/font resolvers into the exact package
   inventory in memory, with the ADR 0147 checklist and plain Issues (UI.md §3.4 words, machine
   reason codes, package-relative `where`). It writes nothing. `publish` stages the files
   outside the library root and imports them through `Library::import_folder`: the vendored
   OGraf schema check, reference checks and content hashing happen once, the same way for
   exports and imports. Identical builds publish to the same immutable version.
3. Manifest. `Document::gdd_schema()` is the field projection; the builder only adds the
   official fields, `v_noplayout` (`recovery: checkpoint`) and the sibling vendor key
   `v_noplayout_designed` with the exact `documentHash` of the embedded document bytes. Assets
   are copied by content hash and verified against it; the thumbnail must be a full-raster PNG
   of the document size; a scan over every manifest/document string refuses anything that
   refers outside the package (URLs, absolute paths, parent traversal).
4. Fonts. `editor::fonts` is a bounded std-only sfnt reader for raw TTF/OTF `OS/2.fsType`
   (every offset checked, only `fsType` interpreted, Robin's bit table and v0–2 vs v3+
   precedence, malformed cases fail closed). Two independent gates: the flag gate and the
   licence gate (byte-identical OFL texts are the only machine-verifiable licence evidence;
   installable fonts additionally need the designer's explicit confirmation). The bundled
   Barlow WOFF2 records are reviewed records verified by exact SHA-256 at first use; the Rust
   reader does not parse WOFF2 and the record says so. The known fallback (ADR 0147 §8) is
   Barlow SemiBold; an unknown or forbidden font falls back only when the caller allows it, and
   the Issue says so. System fonts are never listed or embedded.
5. Fixtures. The positive fixture is the upstream `Barlow-SemiBold.ttf` with its OFL text,
   pinned by hash in `fixtures/designed/fonts/SOURCES.md`; negative cases are patched copies
   generated inside the tests, never committed binaries (D-014).
6. Not in this slice: the editor renderer role and thumbnail capture (the PNG is an input), the
   Save/export HTTP routes, ZIP download, re-import replacing a version. Export never checks
   links (UI.md §3.6).

## Verification and rollback

Tests cover the font reader against the upstream TTF and generated malformed/restricted
copies, both gates, the fallback and refusal paths, the stub runtime refusal, the external
reference scan with negative controls, asset hash and thumbnail checks, and an end-to-end
build → publish → ZIP → re-import round trip whose content hash is stable.

Rollback: remove `build.rs`, `editor::{runtime, fonts, package}` and the font fixtures; the
library importer, renderer and show code are untouched.

## Routes (E2) — 2026-12-13

`http/editor_transfer::{exports,artifacts}` wires the frozen prepare/state/download contracts.
Preparation resolves the exact saved authoring revision and its publication hash, never a later
`latest` lookup. Designed output uses `package::build`/`publish`/`zip_version`; Coded output
archives the bounded immutable inventory without editing source code. Both run the existing
conservative dependency scan; unapproved Coded font files fail closed rather than rewriting code
for a fallback the engine cannot prove safe. Jobs persist their request/revision and source hash.

Cache policy: `<data>/editor/exports`, 10-minute TTL, at most 16 jobs, 64 MiB per ZIP and
256 MiB total ZIP bytes. Oldest jobs are evicted before admission; expired jobs and orphan ZIPs
are removed on cache access. ZIP ids are the SHA-256 of the exact prepared bytes; records use
UUIDs. Download verifies that an unexpired job still references the id and verifies the bytes'
hash. Filenames are bounded ASCII with punctuation/path separators replaced, and the response
sets application/zip, attachment Content-Disposition, ETag and nosniff. The shared library
editor-write guard serializes cache operations across listeners; preparation moves its owned
guard into the blocking build so an HTTP cancellation cannot release it early.

This slice reuses the engine thumbnail already bound to the saved immutable revision rather
than requesting a new CEF paint; fresh capture remains E's integration item. Round two streams
downloads from one opened, hash-verified and rewound file descriptor in at most 64 KiB chunks.
Verification uses a fixed-size buffer on the blocking pool; the HTTP body has the prepared
Content-Length and is pulled with network backpressure, without buffering a whole ZIP. No path
or latest version is re-resolved while sending. Dropping the body drops its file/stream.
The core futures-util dependency is the existing workspace pin, approved by franky on
2026-12-13. Coded unknown-font fallback remains a refusal.
Real-route tests cover Coded code identity, prepare/state/download/reimport and immutable bytes
after a rename; Designed HTTP export/reimport compares the saved playback document and all
exported schema values, then changes the saved document and re-downloads the original bytes.
Unit tests exercise TTL, count eviction, total-byte eviction and per-artifact size refusal.
No CEF/NDI/M2 evidence is implied by those tests.

## Alternatives considered

A second, approximate manifest validator in the editor (rejected: one validator, the library's).
A WOFF2 parser crate (rejected: no new dependency without approval; reviewed records suffice).
Writing packages straight into the library root (rejected: a half-written folder would be a
graphic).
