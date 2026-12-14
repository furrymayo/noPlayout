# 0147. Self-contained OGraf export, safe reimport and font embedding checks

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package A0)
- **Related:** PLAN §7 M5 tasks8–11; IDEA §5.2; UI.md §3.4; ADRs0024,0060,0126,0143–0146

## Context

The library already validates against vendored OGraf v1 schemas offline, rejects archive/path
attacks and publishes immutable versions. `zip` is already a pinned workspace AND core
 dependency (9.8.2); adding another archive or font parser is not authorized. The supplied
fonts are WOFF2, so pretending to read an uncompressed OS/2 table from those bytes is wrong.
Robin's narrow follow-up t_560b50e4 verifies font permissions and the third-party smoke recipe.

## Decision

1. One export transaction in E: validate strict Designed document → sanitize editor state →
   build GDD schema/defaults/actions/stepCount and manifest → generate the exact runtime module
   used in preview → collect hash-verified assets/permitted full font files/notices → render
   engine thumbnail → run dependency checks → validate against OFFICIAL vendored manifest/GDD
   schemas using the existing library validator → write immutable staged package/ZIP. Do not
   implement a second approximate OGraf manifest validator. Publishing an external artifact
   happens only after all blocking checklist rows pass. Folder and ZIP exports contain the
   same inventory/bytes; folder materialization is the app-shell boundary (ADR0146).
2. Default package inventory: one `.ograf.json` manifest, `graphic.mjs`, sanitized
   `noplayout.designed.json`, `assets/<hash>.<extension>`, `fonts/<hash>.<extension>` with notices,
   and engine-rendered `thumbnail.png`. Manifest uses supportsRealTime=true,
   supportsNonRealTime=false, In+Step-derived stepCount, schema defaults and declared custom
   recovery actions. Own-export marker is ADR0143. Reference image/still and its bytes are
   absent; tree eye/lock and local paths are absent. Stable graphic id is retained on save;
   duplicate uses a fresh id. Package byte hashes, not filenames, bind asset identity.
3. No-external-dependencies is an explicit bounded check, not “we saw no import keyword.”
   Walk all manifest entry/thumbnails/schema refs, JavaScript static and literal dynamic
   imports/exports, HTML src/href/poster/srcset, CSS @import/url(), font-face sources and
   runtime asset/font references. Resolve relative to each containing file; canonicalize
   inside the inventory; reject traversal, symlinks, protocol-relative, HTTP(S), file and
   other external schemes, missing files, computed imports/URLs/eval that cannot be proven
   local, and oversized/recursive graphs. Data URLs require a validated bounded media payload;
   no executable HTML/SVG data URL. SVG/XML external refs/scripts and CSS escapes must not
   bypass the scan; unsupported constructs fail closed. An unexplained expression is a
   blocking check result, not success.
4. Designed generation has a constrained dependency graph by construction. Test its output
   lexically AND load it in a browser with outbound networking denied; unexpected attempted
   requests fail the export conformance test. Coded graphics may IMPORT with external dependencies
   as trusted OGraf content plus warnings, but exporting them through the self-contained
   checklist cannot bless an unprovable computed dependency. A conservative scanner is not
   a formal proof of arbitrary JavaScript; report its limits and reject uncertain exports
   instead of claiming a general JS analysis engine. No new parser dependency is smuggled in.
5. Import keeps existing `Library.import_zip/import_folder` boundaries: enclosed paths, no
   symlinks/special files/encryption, case-collision/header/CRC/decoded-byte/compression-ratio
   caps, private staging, cleanup on every error. ZIP and uploaded-folder entries share those
   checks. Validate every relevant manifest/schema/data-default/reference before publication;
   collect bounded issues in deterministic file/schema-pointer order. One plain reason+where,
   optional one technical line, schema path under Details. Import warnings (missing thumbnail,
   unknown own-export sidecar, external dependency) are item metadata, not lost logs.
6. Fonts come from (a) shipped licensed fonts, initially Barlow known-good graphics fallback,
   and (b) user-imported project files plus explicit licence/redistribution confirmation.
   Per franky's root-card policy decision (2026-12-08), system-installed fonts are NEVER
   embedded: give the §3.4 fallback warning. A family name or OS installation alone grants
   no redistribution permission. A separately user-imported file is evaluated as a project
   asset, never by trusting the installed family name. Do not enumerate/copy all installed
   fonts. The list endpoint returns the available source,
   byte hash, family/style/weight and structured embedding verdict.
7. E implements a bounded std-only sfnt reader for raw TTF/OTF: validate header/table count,
   checked offset+length arithmetic, nonoverlapping valid table extents and OS/2 length/version;
   read fsType at its specified offset in that table. Unknown/missing/malformed/unsupported
   files yield unknown, never allowed. Robin's completed report (2026-12-08,
   `2026-12-08-noplayout-m5-a0-fonts-ograf-server.md`) supplies the exact table:
   0x0000 installable, 0x0002 restricted, 0x0004 preview/print, 0x0008 editable,
   0x0100 no subsetting, 0x0200 bitmap-only. OS/2 v0–v1 ignores the upper two flags;
   v2+ applies them. v0–v2 multiple permission bits use the least restrictive flag in
   the standard, BUT M5 conservatively refuses any combination containing restricted.
   v3+ permits at most one permission bit; invalid/reserved combinations are unknown.
   M5 embeds full files, so no-subsetting is compatible; outline files with bitmap-only
   are not. Installable/editable ALSO require redistribution licence evidence. Preview/
   print does not authorize M5's editable Designed-sidecar use; choose licensed fallback
   unless separately reviewed licence evidence explicitly grants that use. Restricted,
   bitmap-only, unknown or unsupported permission is omitted with the exact §3.4 warning
   and a licensed fallback. Never treat installable as “zero copyright restrictions.”
8. Bundled Barlow/UI assets are WOFF2. Until a supported bounded decompressor exists, use a
   reviewed bundled-font metadata record tied to EXACT source SHA256 and licence notice,
   with the fsType evidence produced by a known tool in development and reviewed by Robin.
   Hash mismatch makes the record unknown. Do not label this runtime OS/2 parsing. Arbitrary
   user WOFF2/TTC files require conversion to supported TTF/OTF or a separately approved parser;
   user selection is not permission to trust a self-authored allowed flag. The shipped Barlow
   record is established by Robin's actual bounded FontTools extraction: all nine distinct
   bundled WOFF2 bytes have OS/2 v4, fsType0x0000 and OFL notices. E commits reviewed records
   for each shipped source hash and notice, and independently verifies bytes at runtime.
   Known fallback Barlow SemiBold source hash is
   `4b52ddd4836b592df0e4832b8286956883cdc651b015126bdd18f184b7f90cc3`.
   This exact repository file hash was independently rechecked during A0 review.
   Do NOT ship FontTools/Python as a runtime dependency or claim the Rust reader parses WOFF2.
9. Fallback is a bundled permitted font copied into the package, referenced explicitly by
   generated CSS and thumbnail/preview, so another host gets the SAME fallback, not its own
   system default. Keep original author intent in the private authoring document; export's
   sanitized playback document records the fallback mapping and never packages forbidden
   bytes. Font warning allows Export anyway; manifest/dependency/thumbnail failures never do.
   The font-name interpolation and warning text are exactly UI.md §3.4.
10. Thumbnail is a lossless full-raster CEF paint via ADR0145, then a defined downscale for
    library display if required; manifest points at PNG. Coded thumbnail Capture uses that
    graphic's preview; Choose file validates/decodes bounded static image bytes. No JPEG
    reconstruction stands in for the engine's lossless paint. Image uploads impose decoded
    pixel as well as byte caps to bound allocation. File extensions/MIME are verified rather
    than used as the only parser validation. Images and fonts are awaited before capture.

## Verification and open source-dependent work

E tests official manifest validation, defaults/type mapping, a missing/corrupt asset and font,
reference absence, same ZIP/folder inventory, dependency escape/obfuscation controls, malformed
font tables and each permission bit combination, warning versus blocking export, immutable
reimport classification and thumbnail revision identity. No fixtures already in the repo are
rewritten. No new crate/npm dependency is needed for the chosen core path. If an unsupported
font/image format becomes a requirement, STOP that item and return named options to Caleb;
do not silently remove IDEA features or add an unpinned parser.

The font bit-table and WOFF2 extraction evidence are now in Robin's completed report and
`evidence/repo-fonts.out`; the parser and reviewed metadata registry remain E implementation.
This is technical evidence, not a blanket legal ruling. K uses Robin's pinned ograf-server
recipe only as interoperability smoke, never the schema authority.

## C1 font attestation (franky, 2026-12-13)

The approved `fontUpload` multipart request is `FontUpload { file,
redistributionConfirmed }`, mirrored in Rust/TypeScript, frozen route fixture and shared
contract tests. The confirmation is exactly one text part containing literal `true` or
`false`; missing, duplicate, file-valued, overlong or malformed confirmation is 422. No
whitespace/coercion/default can turn omission into permission. ZIP/asset/reference uploads
remain ordinary MultipartFile. The existing U2 checkbox value crosses the service adapter;
its label, layout, enabled-state and refusal wording are unchanged.

The atomic content-hash upload record stores the font metadata and confirmation together.
Legacy Font records carry no confirmation and remain unknown; a false upload never provides
licence evidence. Re-upload can revoke the stored confirmation. Resolving a runtime font
rehashes its bytes and re-evaluates fsType plus the stored licence evidence. Reviewed bundled
hashes retain their independent verified evidence. Attested installable fonts may pass;
restricted/bitmap-only/unknown do not, and editable/preview-print still need reviewed evidence.

Save reads this verified upload source. Export preparation checks local hash-bound attestation
again while resolving the exact saved version's font bytes; an imported document cannot grant
itself permission by putting `attested` in its sidecar. Artifact download stays bound to the
already prepared bytes. Tests cover strict multipart input, false/true/revoked consent,
read-back/reopen, and upload -> Save -> HTTP export with no injected font resolver. Capture in
that test is explicitly fake; it is not CEF/NDI acceptance evidence.

Coded export uses the same local hash-bound permission source for raw project fonts, in
addition to reviewed bundled hashes. It copies the exact original font/code files when
permission passes; unknown/forbidden fonts still fail, and it never rewrites arbitrary code
to implement fallback. The new coded-font permission issue text is a wording placeholder.

## Alternatives considered

Relying on installed system families makes exports machine-dependent. Trusting document
fsType metadata lets an upload declare itself embeddable. A regex matching only http/import
misses relative graph escapes and CSS/font URLs. Shipping a reference image as an asset
violates the explicit editor-only promise. These alternatives are rejected.
