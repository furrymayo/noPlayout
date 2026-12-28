# ADR 0197: M6-Mac artifact-only release workflow and dependency gates

- Status: proposed (accepted when Caleb approves the PR)
- Date: 2026-12-16
- Scope: PLAN §7 M6-Mac task 6 and §8.1; stacked on ADR 0196

## Context

The arm64 DMG pipeline exists in `cargo xtask dmg --release`. The existing
`ci.yml` is shared with M5 and remains untouched. M6 needs tag-triggered
installer artifacts and both OSV and cargo-deny checks, without publishing
an installer or enabling public signing/notarization.

## Decision

Add `.github/workflows/release.yml`, triggered by tags `m6-mac` and `v*`,
manual dispatch, and path-filtered pull requests (drafts included). The
filter includes the workflow, xtask, packaging/entitlements, app/renderer,
install docs, Rust build inputs and web inputs. Manual dispatch requires
the workflow to exist on the default branch; the PR trigger exercises its
first introduction instead. No per-branch push build is added.

Use the existing SHA-pinned actions and `permissions: contents: read`.
Three independent jobs run:

1. `macos-latest`, guarded to require arm64, exports the pinned CEF and runs
   `cargo xtask dmg --release`. It mounts the single resulting DMG read-only,
   verifies its inner app with `codesign --verify --deep --strict`, unmounts
   on exit, and generates/verifies a relative-filename SHA-256 sidecar. Upload
   both files together, without recompressing the DMG, for 14 days.
2. OSV Scanner **2.7.1**, installed from its Linux amd64 release binary with
   a committed SHA-256 checked before installation. The digest is from that
   release's `osv-scanner_SHA256SUMS`, cross-checked with the GitHub asset
   digest. Scan recursively so new supported lockfiles join `Cargo.lock`
   and `web/package-lock.json`. Enable all vulnerability results and disable
   Go/Rust call analysis: no source build scripts run, and no finding is
   hidden as uncalled. Save JSON on failures too, for 14 days.
3. `cargo deny --locked check`, using exactly `ci.yml`'s pinned 0.22.1 Linux
   musl archive and checksum recipe, checks all configured target graphs.

No ignore configuration or dependency changes accompany this workflow.
An OSV finding fails its job. A lockfile match is not proof of reachable
code; reports must say **reachability not assessed** unless separate
analysis establishes it. Package/version/advisory and any failures belong
in the PR and handoff. Only Caleb can approve exclusions and their reasons.
The jobs are independent: a DMG artifact can exist on a failed overall run;
its existence is not release clearance.

## Boundaries and consequences

No GitHub Release is created and no write permission is requested. Caleb
owns merge, tags and release publication. Workspace version controls image
naming (ADR 0196); a `v*` tag does not rewrite it or establish version parity.
Artifacts expire and are candidate build outputs, not immutable releases.

Public signing/notarization stays off, with only a comment pointing to
`docs/install/macos-signing.md`. The existing ad-hoc integrity signatures
are not Gatekeeper trust. No credentials or credential readers are added.
This workflow does not establish clean-machine installation, macOS 27 UI
approval, real NDI output, M2 recovery/soak/timing or post-M5 first-air parity.
Public standard runners follow PLAN §8.1; no larger runner or paid lane.

## Verification and rollback

Run actionlint, OSV 2.7.1 locally, the existing Rust quality/licence gates,
and inspect this PR's exact-head release run and artifact inventory. Keep
raw failures; do not turn a scanner/network failure into a clean result.
Review remains independent and does not constitute merge approval.

Rollback before merge: leave this stacked branch unmerged. After a separately
approved merge, revert this workflow/ADR/docs change; no application install,
release, tag, setting or credential is modified by the implementation.
