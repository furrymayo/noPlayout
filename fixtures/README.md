# Test fixtures

- `basketball-ograf-package/`: Caleb's Basketball OGraf Package (six graphics, README,
  `preview.html`), committed byte-identical to the extracted package that D-012 checked (source zip
  sha256 619394bb…9f38; the zip itself is not in the repo). Apache-2.0 as part of this repository;
  the bundled Barlow fonts keep the SIL Open Font License (`*/lib/fonts/OFL-Barlow.txt` stays
  beside them). `SHA256SUMS.basketball` lists every file
  (`cd fixtures/basketball-ograf-package && shasum -a 256 -c ../SHA256SUMS.basketball`).
  Two files are ours, not Caleb's, and are not in that list: `noplayout.recovery.json` (the
  recovery declarations, PLAN §2.13.3a) and `noplayout.recovery.audit.json` (its declaration
  audit, every timer-pattern match by file, line and line hash mapped to a timer or a reason).
  `cargo test -p noplayout-core --test recovery_audit` (every CI lane) rescans the package,
  fails on any unlisted match or unused timer, and proves every listed file is still
  byte-identical with exactly those two extra.
- `oes/`: the OES scoreboard corpus (D-013); see `oes/README.md`.

- `frame-oracle/`: the frame oracle (PLAN §5.5); geometry in `crates/noplayout-oracle/src/layout.rs`.
- `noplayout-test-pattern/`: the built-in test pattern (PLAN §2.10.3, ADR 0092): bars, a 16-step
  alpha ramp 0–255, a moving box and the channel name. Embedded in `noplayout-engine`
  (`crates/noplayout-core/src/testpattern.rs`) and served at `/builtin/test-pattern/`; a unit test
  checks the embedded copy against these files and validates the manifest through the library.
- `recovery-probe/probe-static`, `probe-timed`: the recovery probes (PLAN §2.13.6); `probe-static`
  must stay free of timers, rAF and time reads.

M1 still adds the alpha-ramp and gradient/shape fixtures and goldens (task 10).
