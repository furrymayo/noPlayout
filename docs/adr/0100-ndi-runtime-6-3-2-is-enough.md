# 0100. NDI runtime 6.3.2 is enough for M2; 6.4 is not required

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** franky (t_2d28b380), on Rayleigh's question of 2026-11-30
- **Related:** PLAN.md §3 (grafton-ndi 3.0.0), §5.1 item 3 (timecode), §7 M2 done-when; ADR 0083

## Context

M2's done-when reads "with the NDI 6.4 runtime installed on two machines". The reference M2 mini
has the vendor-installed **NDI SDK APPLE 6.3.2.0** runtime (`/usr/local/lib/libndi.dylib`,
universal) and NDI Tools. The question is whether anything noPlayout uses needs 6.4.

## Facts

- grafton-ndi 3.0.0 (our pin) states its tested SDKs as "6.1.1 Standard; 6.3.2 and 6.4.0.2
  Standard and Advanced" (crate README). It loads the runtime dynamically through
  `NDIlib_v6_load`, the same v6 ABI on 6.3.2 and 6.4.
- The only 6.4 change PLAN names is the timecode synthesizer drift fix. noPlayout never uses
  `Timecode::SYNTHESIZE`: every frame carries `tc(k)` explicitly and every sender has
  `clock_video(false)` (PLAN §5.1 item 3), so that fix doesn't affect us.
- The calls M2 uses (sender create, async `submit_video` with owned frames, `connection_count`,
  metadata, finder, receiver `capture_video`) all exist in 6.3.2. M2 worker A's loopback test ran
  on the mini's 6.3.2.0: 120 of 120 frames on the Fill+Alpha, FILL and KEY sources, 0 timecode
  errors.

## Decision

M2 accepts **NDI runtime 6.x from 6.3.2 up** (6.4 included). The done-when's "6.4" is read as
"a current NDI 6 runtime"; the reference runs on the mini use its 6.3.2.0 and record the runtime
version in each results file (the output process reports it in `Event::NdiRuntime`). Nobody is
asked to upgrade the mini for M2.

## Consequences

- S1b/S7b and the receiver-side oracle on the mini are valid on 6.3.2.0.
- If a later run shows a 6.3.2-only defect, it gets its own ADR and the done-when line is
  tightened then; until then no minimum above 6.3.2 is enforced in code.
- The interop machine (Studio Monitor + OBS/DistroAV) may run any current NDI 6 release.
