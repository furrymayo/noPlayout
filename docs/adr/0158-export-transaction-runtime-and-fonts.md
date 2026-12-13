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

## Alternatives considered

A second, approximate manifest validator in the editor (rejected: one validator, the library's).
A WOFF2 parser crate (rejected: no new dependency without approval; reviewed records suffice).
Writing packages straight into the library root (rejected: a half-written folder would be a
graphic).
