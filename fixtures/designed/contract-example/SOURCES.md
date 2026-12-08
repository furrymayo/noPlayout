# Contract example sources (A0)

This is schema-complete contract data, NOT an editor-built M5 F1–F7 export or a rendered package.
It has all five element kinds, seven fields/bindings, In/Step/Out, update tracks and both actions.

The PNG is copied byte-for-byte from
`fixtures/basketball-ograf-package/bball-sponsor-bug/thumbnail-small.png`:
SHA-256 `9f2d716007711a324942a2702010d33b6c986b3c6614deb09963b99476e8e7e3`.
The copy is in this directory's `assets/<hash>.png`; the old fixture is unchanged.

The font is referenced by byte identity, not copied here:
`fixtures/basketball-ograf-package/_dev/shared/fonts/barlow-latin-700-normal.woff2`,
SHA-256 `2d797dd8b35dcb3413e1af9d7052b3f4f8c341a147cdcb01f4f06af80db53289`.
The notice is the adjacent `OFL-Barlow.txt`,
SHA-256 `4877e0c1b66f0b16cc3ebc4801c4def24c06252f618b9229428b20c7387aa0c0`.
Robin's completed 2026-12-08 M5 A0 report reviewed that exact WOFF2's OS/2 v4/fsType 0
and its OFL notice. Metadata is `source: reviewed`, not a claim that A0 parsed WOFF2.
Rust tests hash the actual source bytes and notice against the document.
E must still independently verify/overwrite authoring metadata and collect permitted bytes.

The editor reference hash (all `d`) is deliberately synthetic; it has no bytes. It is not a
runtime asset, and pure runtime projection removes the entire editor object. This directory
therefore is NOT render-complete. No visual, legal-parser, NDI or third-party pass is claimed.
