# 0009. Shaped vs unshaped defaults, per output mode

- **Status:** accepted (DECISIONS.md: Decided (Caleb, D-010), bench-confirm in M2)
- **Date:** 2026-11-26
- **Deciders:** Caleb; franky
- **Backfilled:** yes, 2026-11-27, from DECISIONS.md E-009 at 561e4a6 (text copied verbatim, grouped into this template; E-035)
- **Related:** DECISIONS.md E-009 (561e4a6), PLAN.md, docs/01-decisions.md D-010

## Context

- **Context.** CEF paints premultiplied BGRA. NDI documents BGRA as not premultiplied. Keyers differ on separate fill/key.

## Options considered

_Not recorded separately in DECISIONS.md; see Decision._

## Decision

- **Reason.** Fill + Alpha follows NDI's own convention, which receivers expect. For separate sources, a shaped fill is the
  traditional linear-key default (CasparCG's fill is shaped) and needs no division, so it can't amplify noise in
  low-alpha edges.

## Consequences

- **Choice (D-010).** Fill + Alpha: **unshaped** (straight) BGRA, un-premultiplied from CEF; Shaped available under Advanced
  for receivers set to premultiplied. Separate Fill & Key: **shaped** FILL (CEF's premultiplied RGB, i.e. composited over
  black) plus a KEY of R=G=B=A; Unshaped one click away.
- **Gate.** M2 bench test on Caleb's switcher with the alpha ramp and antialiased text at its normal CG key setting. If
  Unshaped looks right there, the Separate default flips before M2 closes, recorded in this entry's ADR.

## Bench result (2026-12-04, D-045): the gate is met, Shaped stays the Separate Fill & Key default

- `RUN-BENCH.command` (kit `m1-166-g5f951b5`, `BENCH.md` §A/§B) on Caleb's switcher: Separate Fill & Key keyed
  correctly in **both** Shaped and Unshaped at the switcher's normal key setting, so nothing flips: **Shaped stays the
  default** (D-010 closed). The NDI sources appeared once the check-again fix was in (PR #7, 5f951b5). Second-machine
  interop (NDI Studio Monitor, OBS + DistroAV on the second Mac mini, Fill + Alpha and Fill & Key) worked.
- **Not a noPlayout item, does not gate M2:** an NDI→SDI path through a single Magewell Pro Convert into an ATEM luma
  key cannot key correctly: SDI carries no alpha, and a luma key is the wrong key type. The ATEM path needs FILL and
  KEY on two converters into a linear DSK (Pre Multiplied Key on for Shaped). Caleb is sourcing a second converter; that
  check is a post-M2 bench item (STATUS.md).
- Source: `docs/01-decisions.md` D-045 (main 5912b2a). Status line above unchanged: the decision was accepted on
  2026-11-26; this records that its gate passed.
