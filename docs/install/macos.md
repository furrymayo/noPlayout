# Installing noPlayout on macOS (Apple Silicon)

This is the M6-Mac **ad-hoc-signed, not notarized** first-air package (D-022).
It is not a public release or proof of a qualified show build. The first-air
image must be rebuilt from post-M5 main and pass the M2 checks below.

## Prerequisites

- Apple Silicon Mac. The reference for first air is the M2 Mac mini with 8 GB
  and macOS 27.2.x (D-020/D-021); the Studio build proves wiring only.
- Install **NDI® Runtime 6 for macOS** yourself from
  <https://ndi.link/NDIRedistV6Apple>, and accept NDI's terms. noPlayout detects
  the runtime; it does **not** bundle it, NDI Tools, or the SDK (E-011).
  NDI information: <https://ndi.video/>. NDI® is a registered trademark of
  Vizrt NDI AB. See `packaging/macos/NDI-TERMS.txt` for the scoped notice.

## Install and approve once

1. Open `noPlayout-<workspace-version>-arm64.dmg`.
2. Drag **noPlayout.app** onto **Applications** in the disk-image window.
   Do not run a show from the mounted image. Eject it after copying.
3. Open noPlayout from Applications. Because this build is ad-hoc signed and
   not notarized, macOS may refuse to open it on the first attempt.
4. On **macOS 27**, open **System Settings → Privacy & Security**, find the
   blocked noPlayout entry, and choose **Open Anyway**. Confirm the subsequent
   macOS prompt. Do this only for a build you trust. This is D-022's supported
   one-time approval path; do not disable Gatekeeper or strip quarantine.
5. Open noPlayout again if macOS does not do so for you.

The Gatekeeper UI steps still require a hands-on macOS 27 check. An ad-hoc
signature passes integrity verification but does not establish a developer
identity: `spctl` rejection is expected, not a successful notarization.

## First launch and NDI

D-018 calls for the first launch to open the **Output Setup** wizard. The
wizard already supports first-launch settings (`defaults` status) and its
**Skip for now** action, and applies its draft before the Test step. However,
at this pipeline's base revision the shell defaults to **Playout** and has
no automatic first-launch redirect. Until that separate product gap is fixed,
open the gear menu → **Output setup…**. This document does not claim an
automatic first-launch flow that the current code does not implement.

The wizard steps are Format → Channels → Outputs → Test. Finish returns to
Playout. Test only on isolated outputs, not an on-air channel. Reopening the
wizard uses existing settings, rather than treating every launch as new.

When the runtime is absent, the wizard and Health show the missing-runtime
box with the macOS install link and **Check again**. NDI outputs report
**NDI Runtime not installed** / **Not sending: NDI Runtime not installed**.
After installing the runtime, use Check again (or restart the app). The
packager's NDI-absence check deliberately does not require or install a
runtime on the build machine.

User settings, library, shows, logs and caches live under
`~/Library/Application Support/noPlayout`. Replacing the app does not erase
them. Quit the app before replacing it; back up that data folder separately.
Never use the real folder for a packaging dry run.

## Build / wiring verification

From a clean checkout with the pinned Rust toolchain, Node 24+ and Xcode
command-line tools:

```sh
cargo xtask cef
cargo xtask dmg --release
```

This builds web assets, the Tauri app, engine, output and renderer. It assembles
`target/release/dmg-stage/noPlayout.app`, signs Mach-O leaves and containing
framework/helper/renderer/app bundles inside-out with **only** `--sign -`,
checks that no `libndi*` / `Processing.NDI*` entry exists, and uses built-in
`hdiutil` to make `target/release/noPlayout-<workspace-version>-arm64.dmg`.
`dmg-bundle-files.txt` is the full relative inventory alongside it. Debug
builds omit `--release`. Other OSes print `macOS only` and exit 2; Intel Mac
packaging is not this milestone. No `tauri-cli` is needed.

For an isolated smoke, mount the image read-only, copy the app into a scratch
directory, and run its `Contents/MacOS/noplayout-engine --self-test` with
`TMPDIR` pointing to scratch. The self-test uses private temporary caches and
local sockets, not the ordinary engine data directory or port 8686. Unset
`NOPLAYOUT_ENGINE`, `NOPLAYOUT_RENDERER`, `NOPLAYOUT_OUTPUT` and
`NOPLAYOUT_HOST_DIR` overrides before the smoke so relocation is really tested.
Set `NOPLAYOUT_DATA_DIR` to scratch for any ordinary-engine or app launch;
ordinary settings must also select unused HTTP/RossTalk ports before starting.
Do not launch an unconfigured ordinary engine against another user's ports.

## Still required after M5, before first air

- Rebuild the image from post-M5 main (including that revision's NOTICE).
- Clean-machine/VM installation, drag-to-Applications and first launch.
- macOS 27 Gatekeeper Open Anyway clicks and reopening behavior.
- Automatic first-launch Output Setup routing fixed and exercised.
- M2 installation plus the M4 show smoke, with a real NDI receiver.

The Studio's bundle self-test is not any of these rows and is never a timing
gate. Public Developer ID signing/notarization remains **off**; see
[macos-signing.md](macos-signing.md).
