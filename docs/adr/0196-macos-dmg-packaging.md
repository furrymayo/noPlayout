# ADR 0196: M6-Mac ad-hoc application and DMG assembly

- Status: proposed (accepted when Caleb approves the PR)
- Date: 2026-12-16
- Scope: PLAN §7 M6-Mac task 5, R6, D-018/D-022, E-011

## Context

`cargo xtask bundle` creates only the renderer's macOS app, with CEF and five
helpers. The Tauri shell is built as a normal Cargo executable with the UI
embedded (`custom-protocol`); tauri.conf.json has `bundle.active: false`.
First air needs a relocatable arm64 `.dmg`, not tauri-cli, credentials,
notarization or an installed NDI runtime on the build host.

## Decision

`cargo xtask dmg [--release]` builds web before the app, engine/output, and
the existing renderer bundle. It creates `noPlayout.app` directly:

- `Contents/MacOS`: noplayout-app (main), noplayout-engine, noplayout-output.
  App engine lookup and explicit environment overrides remain unchanged.
- `Contents/Frameworks/noplayout-renderer.app`: the existing CEF bundle,
  framework and all five helpers. The engine recognizes `Contents/MacOS`
  and resolves its renderer through its parent's Frameworks directory;
  development/kit sibling lookup remains unchanged. CEF initialization explicitly
  sets `main_bundle_path` and `framework_dir_path` to the renderer's own bundle:
  CEF defaults target the outermost app (the Tauri shell), which otherwise
  traps before Hello when the signed renderer is nested. A signed standalone
  copy and an explicit-path probe both passed, isolating the default-path issue.
- `Contents/Resources/host`: the fresh built host runtime. The same bundled
  engine resolves this location, retaining its explicit override and dev path.
- `Contents/Resources/licenses`: LICENSE, append-only NOTICE, scoped NDI
  flow-down terms, exported Chromium credits and CEF copyright notice, IJG,
  OGraf and Barlow/Inter/JetBrains Mono licence texts.

The app plist gets productName, identifier and the .icns path from the Tauri
config; its version is the xtask package's workspace-inherited version. If
Tauri supplies an explicit different version, packaging fails. No tag logic.

Fail closed for missing/empty required resources, escaping/broken symlinks
and any `libndi*`/`Processing.NDI*` name (case-insensitive) anywhere in the
bundle, including aliases. Run the existing renderer copyleft graph gate;
it produces no licence texts, so resolve IJG from locked Cargo metadata.
The CEF exporter has CREDITS.html and the CEF version-header BSD notice;
copy these from that same exported distribution, not a fetched new version.

Sign all Mach-O leaves, the CEF framework, each helper, the renderer and the
outer application inside-out. Use only `codesign --force --sign -`, with
separate in-repo helper entitlement files (JIT for renderer/GPU). Signing
never uses `--deep`; verification uses `--verify --deep --strict`. Make a
UDZO image with hdiutil and an Applications symlink, named
`target/<profile>/noPlayout-<workspace-version>-arm64.dmg`. Other OSes print
`macOS only` and exit 2; Intel Mac packaging is out of this slice.

## Consequences and boundaries

Ad-hoc signatures provide bundle integrity, not Developer ID trust. Gatekeeper
rejection is expected. Document macOS 27 Open Anyway; never disable Gatekeeper.
The public Developer ID/notarytool/stapler insertion points are documentation
only, off until Caleb approves secrets and public release (PLAN §8.1).
Hardened-runtime/notarization entitlement qualification is not proved by the
ad-hoc smoke. No credentials or identity readers are added to code/workflows.

A relocated-copy headless self-test proves renderer/helpers actually run
inside the bundle with private temporary caches/local sockets, not a build
checkout fallback or the ordinary user data/port. Studio results are wiring
only. Clean-machine install, macOS 27 Gatekeeper clicks and post-M5 M2
install/M4 show smoke remain physical acceptance rows. Rebuild from post-M5
main before first air; this PR builds the packaging pipeline on current main.

Inspection found an existing D-018 gap: the shell defaults to Playout, with
no automatic first-run redirect, although Output Setup handles defaults.
Install docs disclose the manual gear-menu entry; automatic routing is a
separate product fix, not a packaging workaround or new UI wording here.

## Verification and rollback

Unit tests cover plist identity/XML escaping/version drift, recursive sorted
relative inventory, missing resources, forbidden NDI names in fake trees and
bundle-vs-development runtime lookup. Build/mount/strict signature verification,
expected spctl rejection, relocated real-CEF smoke and inventory/size evidence
are required. No installed app or real user data is modified; rollback is to
leave the feature branch unmerged and discard its owned staging/image files.
