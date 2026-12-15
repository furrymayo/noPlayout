# 0181. OES facts follow clockBurn's verified reference; real captures gate the decoder

- **Status:** accepted 2026-12-14 (Caleb "merge 33", D-067). Was: proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-14
- **Deciders:** franky, card t_56c70035; Caleb approves the PR
- **Related:** D-066 (1), D-011, D-013, E-023, ADR 0023 (real captures gate decoders), ADR 0182 (shared source layer),
  PLAN §2.8 "OES in v1" and "Test corpus", §7 M4.5-S2 tasks 4 and 7

## Context

Rev 1 took the OES framing from Caleb's `unc-virtual-score-server` `protocol.py` and wrote that OES "has no checksum", so
decode errors could only be found by length and field range (PLAN §2.8 and the rev 1 process notes). `protocol.py`
never checks one, and neither did any earlier decoder.

clockBurn's protocol reference (`docs/reference/oes-protocol.md`, clockBurn ab12284) and parser
(`crates/cb-clock-proto/src/oes.rs`) show from real controller output that every frame ends `… Outputs · Checksum · CR`
with `checksum = sum(STX..=Outputs) & 0x7F`, plus `0x20` if below `0x20`. It matches all 52,387 captured baseball frames
and the real football frame; plain `& 0x7F` fails on the 1,901 frames that need the `+0x20`; excluding STX matches none.
The live field-hockey capture (1,196 frames, 2026-09-20) has a valid checksum on every frame and settled the clock-stop
bit (bit 7 of byte 2: set = stopped). The same reference gives each sport's exact frame length; several differ from
what the Python simulators build.

D-013 made the simulator-generated corpus noPlayout's S2 gate. Those simulators write no Outputs byte and no checksum,
build four sports at the wrong length and set the stop bit on every frame. Counted over the committed M0 vectors
(2,160 packets) with clockBurn's layout table and checksum rule: **19** pass the checksum, by coincidence of their filler
byte; 960 have a length no real layout uses (all of football, soccer, volleyball and wrestling); and **14** are
accepted, because five of the 19 checksum passes are volleyball packets at the unsupported length 42 (real: 45).
clockBurn's parser checks the checksum before the layout, so its counters over the corpus are 2,141 bad checksum,
5 unknown layout and 14 ok (per-file table in PLAN §2.8 "Test corpus"). A corpus written from the same assumptions as
the decoder could not have caught this.

## Options considered

1. **Keep rev 1's framing and the D-013 corpus.** Wrong against real consoles: frames would decode without a link check
   and the stop bit would be masked off. Rejected.
2. **Adopt clockBurn's facts; keep only simulator streams, regenerated.** Fixes the framing, but the gate would still be
   data written from the decoder's own model.
3. **Adopt clockBurn's facts and gate on real captures plus the regenerated synthetic corpus.** (Chosen.)

## Decision (proposed)

Option 3.

- PLAN §2.8's OES facts follow clockBurn's reference: frame layout, the exact `(type, length)` table, the checksum
  (checked; failures dropped and counted as DecodeErrors), the Outputs byte, digit encoding, the clock-stop bit exposed
  as a debounced `Clock running` field, 10 frames/s cadence, serial 9600 8N1. Where clockBurn's reference marks a fact as
  code-only or doc-only (tenths mode, several layouts), noPlayout treats it the same way.
- The checksum is 7-bit and blind to bit 7, so values derived from bit-7 flags are debounced across frames rather than
  trusted per frame.
- S2's decoder gate is (1) clockBurn's real captures with clockBurn's expected counts and golden timelines for every
  field noPlayout decodes, and (2) the D-013 simulator corpus **regenerated** with the vendor lengths, an Outputs byte,
  a valid checksum and both stop-bit states, labelled synthetic, for the layouts no capture covers yet. The M0 vectors
  stay byte-identical as a negative case with exact expected counts per file, kept as separate counters (checksum-valid,
  supported layout, accepted, and the parser's bad-checksum and unknown-layout rejections under its checksum-first
  order); no count is inferred from another.
- The decoder covers every field of every layout, not only clock fields (clockBurn's decoder today), using
  `protocol.py`'s offsets checked against clockBurn's per-sport maps and the captures; a real capture wins any
  disagreement, and each disagreement is listed in `fixtures/oes/README.md`.
- Captures come in under neutral file names with `.cbclk` headers redacted; the bytes of every record are unchanged.

## Consequences

- The S2 decoder rejects the current M0 vectors; tests that assumed they decode change in S2, not before.
- A first-game live console check stays recommended (not a gate) for sports with no real capture yet (all but baseball,
  football and field hockey).
- The decoder and the captures live in the shared home ADR 0182 settles (D-066 (2)), so clockBurn gets the full field
  set too.
