# 0111. Harness geometry knob `NOPLAYOUT_SIZE`: one parser, invalid sizes refused, geometry-mismatch rows never pass, no HD surrogate counts as UHD

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-05
- **Deciders:** franky (card t_03812d23, M2 post-merge fix-up part B), on the independent review's R5
- **Related:** PLAN.md §2.10.1 (the eight formats), §5.6, §6.1 (R3: "drop 2160p" is a deferral only by
  Caleb), §6.2 (S1b: all 8 formats, 10 min each); D-015 (all formats stay required), D-019 (Windows/Linux
  deferred, not Mac geometry), D-038/D-040/D-044 (the first-air exception is the 1080p59.94 A row's alone);
  ADR 0097 §3 and §5 (S1b rows as rates until M4: superseded in part by this ADR), ADR 0104, ADR 0109 (the
  engine's first-air timing profile), ADR 0112 (evidence redaction); M4 card t_d0d66944 and its C0
  sub-card t_ed1f3146 (the settings store owns the channel format for operators)

## Context

`noplayout_core::program::format_from_env()` fixed the channel at 1920×1080 and read only
`NOPLAYOUT_RATE`; the output process parsed `NOPLAYOUT_RATE` again with its own code. The M2 kit's
four "2160p" S1b rows therefore ran at 1080p geometry with a `TODO(M4)` note (ADR 0097 §3), and the
review found a labelled 2160p29.97 row with `pass: true` at HD geometry. PLAN §6.2 requires all eight
formats of §2.10.1 on the reference Mac, D-015 keeps them required, and the only way to defer a
format is Caleb's written deferral (§6.1 R3). The settings store that gives channels a configured
format is M4's (t_5257ea50 / t_ed1f3146), and duplicating it in M2's fix-up would collide with that
work.

## Options considered

1. **Wait for M4's settings store** and keep the HD rows labelled 2160p: no evidence for four of the
   eight required formats until then, and the label invites exactly the misreading the review found.
2. **A second size parser in the output process** beside the engine's: two processes could disagree
   about one variable (the review's R4 is what disagreement between judge paths costs).
3. **One harness knob, one parser (chosen).** `NOPLAYOUT_SIZE` beside `NOPLAYOUT_RATE`, parsed by a
   single pure function in `noplayout-proto` (where `Format` lives), used by the engine and the output
   process; the renderer keeps receiving the resolved `Format` in `RendererConfig`. No settings-store,
   UI or wizard work.

## Decision

1. **The one parser.** `noplayout_proto::Format::with_overrides(rate: Option<&str>, size:
   Option<&str>) -> Result<(Format, Vec<String>), FormatOverrideError>`: pure (no environment, no
   logging). `NOPLAYOUT_RATE` keeps its semantics (a bad value is a returned warning and the rate stays
   59.94). `NOPLAYOUT_SIZE`: unset, empty or blank → 1920×1080; `1920x1080` or `3840x2160` (trimmed,
   lowercase `x`, exactly) → that geometry; **anything else is an error**, never a silent 1080p.
   `Format::UHD2160P5994`, `Format::ENV_RATE`, `Format::ENV_SIZE` and `Format::SUPPORTED_SIZES` are
   the constants.
2. **The engine refuses to start** on an unsupported size: `format_from_env()` returns
   `Result<Format, FormatEnvError>` and `noplayout-engine` prints `refusing to start: NOPLAYOUT_SIZE=…
   is not a supported size: use 1920x1080 or 3840x2160` and exits non-zero. It logs the resolved
   `channel format` once. The function stays in `program.rs` as the one place the engine resolves a
   format from the environment; M4 C0 reconciles the settings store with it there.
3. **The output process uses the same parser** for `NOPLAYOUT_RATE` / `NOPLAYOUT_SIZE` (no new IPC
   message; geometry itself still arrives with every paint in the ring's `PaintMeta`, and the NDI
   senders size their frames from it). A bad rate is now warned and ignored in the output as in the
   engine (it used to exit); an unsupported size is refused in both.
4. **The kit records geometry and never counts a surrogate.** Every S1b row exports `NOPLAYOUT_SIZE`
   (1080 rows `1920x1080` explicitly, 2160 rows `3840x2160`) and passes `--size` to the receiver; the
   row records `requestedSize`, `receivedSize` (from the receiver's report), `mode`, `rate`, the
   engine log's `timing profile:` line (ADR 0109; `unknown` when absent), `ndiRuntime`, `kit`
   (VERSION = `git describe`) and `session` (`launchctl managername`). A row whose received geometry
   differs from the requested one is `pass:false` with `invalid:"geometry mismatch"`, whatever the
   receiver's own verdict; the receiver's `resolution` row fails it too. The D-036 alpha reference is
   taken at each geometry and rate the rows use (a reference of another geometry is refused by the
   receiver). `RUN-FORMATS.command` runs the eight formats only, under the engine's default profile
   (`S1B_VARIANTS=default`). The `TODO(M4)` HD-geometry note and `geometryNote` are gone.
5. **D-038 stays the 1080p59.94 A row's.** Nothing here widens a threshold; the 2160 rows are judged
   with the written thresholds (ADR 0104 and part A's row identity in the judge, R4).
6. **M4 owns the settings store.** This knob is a harness/dev control documented beside
   `NOPLAYOUT_RATE`; the Output Setup wizard, Settings → Outputs and the persisted channel format are
   M4's (D-035, UI.md rev 4.1), and when they land the environment knobs stay as overrides for the
   harness or are retired by M4's own ADR.

## Consequences

- The eight-format matrix can be collected for real on the M2 mini (`RUN-FORMATS.command`, about
  1 h 40 min). Until it is, no 2160p row has passed; the committed "2160p" rows of
  `m2-timing-m2mini-20261204T011318Z.json` and earlier are HD rate rows and are read that way. If a
  format fails, PLAN §6.1 (R1/R3) applies: Franky takes the disposition to Caleb; a TODO is not a
  deferral.
- A 2160p row needs about 4× the convert and NDI bandwidth of 1080p on the same mini; its timing is
  evidence about the mini, judged with the same thresholds. UHD timing on the mini is not known yet
  and nothing here predicts it.
- Tests: the proto parser (unset → HD; each valid size; `1280x720`, `3840X2160x`, `abc`, `0x0`,
  `3840X2160` → `Err`; `3840x2160` + `50`; rate junk warns and is ignored), the engine's refusal at
  the function level (`format_from_vars`), the output's `parse_options` through the shared parser,
  and a web test that a 2160p channel's health block carries its real geometry and label (the health
  JSON already had `format.width/height`; nothing in the UI layout changes).
- ADR 0097 §3/§5: "formats are rates until M4" and `geometryNote` are superseded by this ADR; the rest
  of 0097 stands.

## Amendment 2026-12-07: graphics are told the channel's format (D-050, card t_10d659cd)

**Finding.** The m1-200 2160p rows received 0×0, and STATUS read that as "the frame-oracle pattern
does not decode at 3840×2160". The pattern and the decoder were fine. The engine never told the page
its format. `ChannelState` sent every `load` a hard-coded `renderCharacteristics` of 1920×1080 at
59.94, and the OGraf host (`web/host/loader.ts`) sizes each graphic's slot from it. In a 3840×2160 view
the frame-oracle canvas, sized from that slot, was drawn into the top-left quarter: patch B was absent,
and patch A and the alpha ramp were read at half scale. A local paint-dump run at `NOPLAYOUT_SIZE=3840x2160`
reproduced it (780 of 780 frames unreadable, 11 700 ramp errors). A console probe in the page showed the
window at 3840×2160 and the slot at 1920×1080. On the mini, no frame could be identified, so the
receiver never locked a geometry. The same defect gave every 1080p50/29.97/25 graphic a `frameRate` of
59.94 (the frame oracle doesn't read it, so no timing row was affected).

**Decision.** `noplayout-engine` passes the format it resolved (`format_from_env`, §2) to
`HostBus::start_with_format`. Each channel is built with `ChannelState::with_format`, and every `load`
carries `renderCharacteristics = {resolution: {width, height}, frameRate: rate_num / rate_den}` of that
format (`hostbus::state::render_characteristics`). `ChannelState::new` / `default_render_characteristics()`
keep 1080p59.94, byte-identical to before, for callers that have no format (tests, self-test). M4's
per-channel settings replace the single engine format there.

**Tests.** `load_render_characteristics_follow_the_channel_format` (hostbus): the `load` action's
`renderCharacteristics` for 1920×1080 and 3840×2160 at 59.94, 50, 29.97 and 25, and the 59.94 default
unchanged. RED on the hard-coded value, GREEN on this. `pattern_decodes_at_both_sizes_and_a_half_scale_page_never_reads`
(oracle): the unchanged pattern decodes whole and through the dump crops at 1920×1080 and 3840×2160. The
12-05 page (a 3840×2160 canvas squeezed into a 1920×1080 slot) is unreadable, never a wrong value.
Local paint-dump re-run at 3840×2160 (59.94 and 50): 0 unreadable, 0 ramp errors. The four UHD rows still
need the mini run (`RUN-FORMATS.command`). Until then no 2160p row has passed.

**Result on the M2 mini (2026-12-07, `RUN-FORMATS.command`, kit m1-241, pin 1, noComms running).** The
oracle decoded every UHD frame at all four rates (0 unreadable), so the four rows are real UHD
measurements. 2160p25 A passes (0 events, band 1.60 ms). 2160p29.97 A fails on two host-stall windows
(time-constraint pacer woke 28–51 ms late, 42 unpaired skips, 18 arrival gaps up to 108.9 ms).
2160p50 A and 2160p59.94 A fail on renderer throughput (44–52 and 39–45 paints per second).
**Disposition D-055 (Caleb, 2026-12-07):** 2160p25 A is supported on M2-class (8 GB) hardware;
2160p29.97/50/59.94 A need bigger hardware (PLAN §6.1 R3). Nothing in this ADR changes: the thresholds
are the same for every geometry, and no HD row stands in for a UHD one. Evidence:
`docs/spikes/results/m2-formats-20261207/evidence.md`.
