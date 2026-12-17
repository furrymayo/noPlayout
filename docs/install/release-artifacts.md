# M6-Mac candidate artifacts and dependency checks

The `release` workflow builds **ad-hoc-signed, not notarized** arm64 DMGs.
It does not create a GitHub Release, publish an installer or authorize first
air. [Installation and remaining physical checks](macos.md) still apply.
Public signing/notarization remains [off](macos-signing.md).

## Triggers and outputs

- Tags `m6-mac` and `v*` (Caleb creates tags).
- Manual `workflow_dispatch` after the workflow reaches the default branch.
- Pull requests, including drafts, that change its filtered build/packaging,
  lockfile, web, workflow or install-doc inputs. This exercises the workflow
  before its first merge; branch pushes alone do not start another run.

Three independent jobs run: arm64 DMG, OSV Scanner and cargo-deny. The DMG
job uses `macos-latest`, asserts Apple Silicon, exports CEF and runs:

```sh
cargo xtask cef
cargo xtask dmg --release
```

The CEF export is cached with the same pinned version as ordinary CI. The
workflow mounts the resulting image read-only and verifies the inner app
with `codesign --verify --deep --strict`, then creates and verifies its
SHA-256 sidecar. A failed integrity check prevents the DMG upload.

Under the run's **Artifacts**, download `noPlayout-macos-arm64-<checkout-sha>`.
The archive contains `noPlayout-<workspace-version>-arm64.dmg` and its
`.dmg.sha256` file. After extracting them into the same directory:

```sh
shasum -a 256 -c noPlayout-<workspace-version>-arm64.dmg.sha256
```

The checksum detects changed image bytes; it is not a Developer ID signature
or a notarization ticket. The workspace version, not the triggering tag,
controls the filename. PR builds identify the tested checkout/merge commit;
use the run's head SHA to verify which PR revision triggered it. Retention
is **14 days**; these artifacts are not permanent release downloads.

## Dependency gates

OSV Scanner **2.7.1** uses a checksum-verified pinned release binary on Linux.
The committed digest matches that version's release checksums, not a mutable
checksum fetched during each run. It recursively scans supported lockfiles
(current inventory: `Cargo.lock` and `web/package-lock.json`), includes all
vulnerability results and does not perform call analysis or run source build
scripts. `osv-results-<checkout-sha>` retains its JSON even when findings fail
the job. Missing output after a download/network/scanner failure is not a
clean scan. To reproduce with OSV Scanner 2.7.1 installed:

```sh
osv-scanner scan source --recursive --all-vulns --no-call-analysis=go --no-call-analysis=rust --format=json --output-file=osv-results.json .
cargo deny --locked check
```

Cargo-deny uses `ci.yml`'s pinned **0.22.1**, checksum-verified installation
recipe and the unchanged `deny.toml`. The release workflow does not edit or
replace ordinary CI.

A lockfile advisory match does not establish whether affected functions run
in noPlayout: reachability is **not assessed** by this workflow. Record each
package, version, advisory and reachability status in the PR/handoff. Do
not add ignore entries without Caleb's decision. An independently successful
DMG job can upload an image while a scanner job fails; **the artifact does
not waive that failure or qualify a release**.

The repo is public and uses standard hosted runners per PLAN §8.1. No larger
runner, repository setting, credential or write permission is added. M2
physical acceptance and the post-M5 first-air rebuild remain separate gates.
