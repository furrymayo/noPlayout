# 0169. Fail-closed M5 sandbox kit and cited co-load measurements

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-13
- **Deciders:** franky (t_832ef315, package K); Caleb (D-063)
- **Related:** ADRs 0145, 0148, 0166–0168; D-020, D-021, D-053, D-063

## Context

M4/S1 are on air. M5 tooling must not inherit their profile, launcher or environment.
A memory reading from development hardware is not the8GB M2 co-air verdict. A passing
Rust test process with zero selected cases is not proof that recovery was exercised.

## Decision

`cargo xtask kit-m5` is separate from old `kit`. It rebuilds web and checks R's exact
source/output-digest verifier with requirePlayable=true before native builds. It builds
the editor-feature app only after acceptance-mode UI, bundles CEF, retains R's actual
CEF/recovery executables, then packages an explicit source inventory. No implicit
installation. `--dry-run` is read-only inventory inspection and exits nonzero if any
required binary/runtime/script/scenario inventory is missing. A TODO runtime is refused.

Five RUN-M5 launchers invoke only the fixed M5 sandbox, never current-directory fallback.
Installation is only into the separate M5 root named in the package brief, refuses an
existing destination, and rejects symlink escape. Profiles/work/results are created
inside it, with inherited NOPLAYOUT settings stripped. No live directory/token copied.
Inventory records SHA256 of each file and exact source head; archives exclude profiles,
credentials, dotfiles and parent/absolute entries. Tests cover launcher targets and
symlink/parent escape. First failures and each run's unique timestamp+PID directory
are retained. These rails do not certify that yet-missing fixtures/renderer evidence
are ready; incomplete kit/author modes deliberately fail rather than claim KIT READY.

The integrated-head dry run reports source build products, the canonical playable-runtime
verifier, and stage inventory separately. Its default stage is the builder's exact
`m5-<head>` directory, not an unrelated `m5` directory. Declared integration blockers name
the unfinished editor browser/frame/lossless-capture work (ADR 0156); these declarations
are not proof of preview operation. A successful runtime verifier cannot make missing
recovery executables or unfinished authoring pass. The feature-app build restores the
ordinary production web output on both success and failure, before any later packaging
error can leave the workspace accidentally in acceptance mode. Original build errors
remain errors; restoration failure cannot be reported as a successful build.

AUTHOR now orchestrates F1–F7 plus the linked F4 variant in separate fresh M5 profiles,
retaining logs and native picker paths per fixture. Initial settings reuse only the
canonical pure `settings` factory from the inventory-hashed legacy helper, without
importing legacy fixture/startup/profile-discovery code. Only this run's new process
group is eligible for cleanup. No live-profile discovery or document preloading occurs.
Export read-back imports the canonical frozen GDD projection and checks all seven F5
field kinds, defaults and bindings, image paths and sidecar byte identity. These checks
are not receiver/pixel acceptance. A deliberately not-ready scenario manifest and
missing build dependencies refuse packaging before creating a partial stage.

`co-load.py` uses Python3.9 stdlib, samples at1Hz, tracks process membership by PID+birth,
records per-process RSS/nice, summed sampled peak RSS, compressor use, swap and pressure.
It never kills/reprioritizes anything and leaves noComms unchanged. A caller-supplied
local observer supplies a strict bounded sanitized set of engine/receiver facts; no
credentials/raw Health dump enters these results. Missing observer facts fail, never
become zero counters. The observer adapter remains an E/R integration seam.

The workload is ten minutes baseline, ten visible Edit, ten after leaving Edit, with
2×1080p59.94 and four program/standby renderers, playout previews off, noComms present.
The authoritative fail lines are ADR0145 §Measurement and acceptance (fail paragraph):
editor tree >768MiB twice at1Hz; sustained combined RSS >6144MiB; ANY swap growth or
memory-pressure warning; new on-air recovery, unexpected child restart, existing oracle
failure; editor failure/self-stop also fails co-air usability. Counter reset or changed
head fails, not a new baseline. Soft640MiB remains descriptive, not an invented fail
line. Franky's round-2 D5 defines sustained combined RSS as at least ten consecutive
1Hz samples strictly over6144MiB. A sample at or below the line resets the streak.
Every report prints the sampled peak and total sampled seconds over the line, including
short non-failing excursions; no averaging hides them. D-063 failure prints FAIL and
“Edit not allowed on an on-air machine”; M5 stays open. No extra256MiB swap allowance.

## Verification and limits

Synthetic tests cover clean/failing gates, missing phases, counter reset/head change,
PID reuse, memory units and missing OS observations. Real development --dry-run samples
actual host swap/compressor/pressure and prints NOT_YET_EXERCISED, no app/noComms/NDI
measurements synthesized. Full30minute M2 measurement remains mandatory. Sampled RSS
is not a claimed OS-enforced physical-memory quota or a measured kernel high-water mark.

TODO(M5-K): full author registry/native picker, R recovery receipt and independent
receiver capture/reference sender, E sanitized observer and all required assets/tests
must be integrated before a complete archive/launcher run; see STATUS.md. No M2 SSH,
staging, release, deployment or CI policy change. Rollback: do not install this separate
kit; retain all existing operator profiles and M4/S1 launchers unchanged.
