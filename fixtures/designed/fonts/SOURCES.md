# fixtures/designed/fonts

Positive fixture for the bounded std-only sfnt `fsType` reader (`noplayout_core::editor::fonts`,
ADR 0147 §7, ADR 0158). Byte-identical upstream files; never reformat or re-encode (D-014).

| File | Source | SHA-256 |
|---|---|---|
| `Barlow-SemiBold.ttf` | google/fonts `ofl/barlow/Barlow-SemiBold.ttf`, commit `89f5431f` (Barlow 1.408, Jeremy Tribby) | `86577cb32f8abe3673db53ca0f4221e6856751a4f6730c867e00f720f8bb1fc5` |
| `OFL-Barlow.txt` | google/fonts `ofl/barlow/OFL.txt`, same commit (SIL Open Font License 1.1, no Reserved Font Name) | `186d750eb496a4c17a76385f82be6aea2ac1cf2de074a811d63786cf374ea73f` |

The TTF hash is the pin Robin's report (2026-12-08, fonts/ograf-server follow-up §1.5 (a))
recommends; the reader must read OS/2 version 4, `fsType 0x0000`. Negative cases (restricted,
preview/print, editable, invalid combinations, reserved bits, bitmap-only, truncation, wrong
container) are patched copies generated inside the tests, not committed binaries.
