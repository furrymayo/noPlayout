# macOS public-release signing and notarization — OFF

**Switched on at public release, needs Caleb's approval and secrets
(PLAN §8.1).** None of the steps below runs in `cargo xtask dmg` or CI.
The implemented pipeline always uses ad-hoc `codesign --force --sign -`,
never an identity, keychain, Apple ID, keychain profile or credential.
Do not treat the first-air `.dmg` as notarized or publish it as a release.

These are the manual insertion points for a future, separately approved
release change. The placeholder names below are not real identities or
credentials. Caleb provisions the Developer ID Application certificate and
notarytool keychain profile out of band. Never commit their values, export
private keys, or put Apple credentials in a command line/log/workflow.

## 1. Replace ad-hoc signing, inside-out

After `dmg::build` assembles and validates the full app, replace `sign()`'s
leaf signing with Developer ID, secure timestamp and hardened runtime.
The command shape for **each Mach-O leaf** (CEF framework binary, its dylibs,
engine, output, and the app/renderer/helper executables) is:

```sh
codesign --force --options runtime --timestamp --sign 'Developer ID Application: APPROVED ORGANIZATION (TEAMID)' '/scratch/noPlayout.app/Contents/MacOS/noplayout-engine'
codesign --force --options runtime --timestamp --sign 'Developer ID Application: APPROVED ORGANIZATION (TEAMID)' '/scratch/noPlayout.app/Contents/MacOS/noplayout-output'
```

Then sign containing bundles in the same order as `sign()`, never with
`--deep` for signing. Under
`/scratch/noPlayout.app/Contents/Frameworks/noplayout-renderer.app/Contents/Frameworks`:

```sh
codesign --force --options runtime --timestamp --sign 'Developer ID Application: APPROVED ORGANIZATION (TEAMID)' '/scratch/noPlayout.app/Contents/Frameworks/noplayout-renderer.app/Contents/Frameworks/Chromium Embedded Framework.framework'
codesign --force --options runtime --timestamp --sign 'Developer ID Application: APPROVED ORGANIZATION (TEAMID)' --entitlements packaging/macos/entitlements/helper-gpu.plist '/scratch/noPlayout.app/Contents/Frameworks/noplayout-renderer.app/Contents/Frameworks/noplayout-renderer Helper (GPU).app'
codesign --force --options runtime --timestamp --sign 'Developer ID Application: APPROVED ORGANIZATION (TEAMID)' --entitlements packaging/macos/entitlements/helper-renderer.plist '/scratch/noPlayout.app/Contents/Frameworks/noplayout-renderer.app/Contents/Frameworks/noplayout-renderer Helper (Renderer).app'
codesign --force --options runtime --timestamp --sign 'Developer ID Application: APPROVED ORGANIZATION (TEAMID)' --entitlements packaging/macos/entitlements/helper-plugin.plist '/scratch/noPlayout.app/Contents/Frameworks/noplayout-renderer.app/Contents/Frameworks/noplayout-renderer Helper (Plugin).app'
codesign --force --options runtime --timestamp --sign 'Developer ID Application: APPROVED ORGANIZATION (TEAMID)' --entitlements packaging/macos/entitlements/helper-alerts.plist '/scratch/noPlayout.app/Contents/Frameworks/noplayout-renderer.app/Contents/Frameworks/noplayout-renderer Helper (Alerts).app'
codesign --force --options runtime --timestamp --sign 'Developer ID Application: APPROVED ORGANIZATION (TEAMID)' --entitlements packaging/macos/entitlements/helper.plist '/scratch/noPlayout.app/Contents/Frameworks/noplayout-renderer.app/Contents/Frameworks/noplayout-renderer Helper.app'
codesign --force --options runtime --timestamp --sign 'Developer ID Application: APPROVED ORGANIZATION (TEAMID)' --entitlements packaging/macos/entitlements/renderer.plist '/scratch/noPlayout.app/Contents/Frameworks/noplayout-renderer.app'
codesign --force --options runtime --timestamp --sign 'Developer ID Application: APPROVED ORGANIZATION (TEAMID)' '/scratch/noPlayout.app'
codesign --verify --deep --strict --verbose=2 '/scratch/noPlayout.app'
```

The leaf pass must enumerate **all** actual Mach-O files (as `sign()` does),
not just the two examples above. Bundle-signing applies each helper's final
entitlements. Renderer/GPU V8 paths have `com.apple.security.cs.allow-jit`;
base/Plugin/Alerts currently use empty entitlements. Do not add
`get-task-allow`, disable library validation or unsigned-executable-memory
permissions speculatively. The ad-hoc smoke **does not qualify hardened
runtime**: test all five helper roles with the actual approved CEF version,
confirm the notarization log and re-review entitlements before enabling this.
Keep using `validate_bundle` (including the no-NDI check).

## 2. Notarize and staple the app before making the final DMG

At the insertion point **after inside-out signing, before `hdiutil create`**,
package the signed app as a zip for Apple's submission. `APPROVED-NOTARY-PROFILE`
is the name of a profile Caleb has already provisioned in the keychain; it
is not created or read by today's xtask. No credentials are stored here.

```sh
ditto -c -k --keepParent '/scratch/noPlayout.app' '/scratch/noPlayout-notarization.zip'
xcrun notarytool submit '/scratch/noPlayout-notarization.zip' --keychain-profile 'APPROVED-NOTARY-PROFILE' --wait
xcrun notarytool log 'SUBMISSION-UUID-FROM-PREVIOUS-COMMAND' --keychain-profile 'APPROVED-NOTARY-PROFILE' '/scratch/notarization-log.json'
xcrun stapler staple '/scratch/noPlayout.app'
xcrun stapler validate '/scratch/noPlayout.app'
codesign --verify --deep --strict --verbose=2 '/scratch/noPlayout.app'
spctl --assess --type execute --verbose=4 '/scratch/noPlayout.app'
```

Proceed only if notarytool reports **Accepted**, stapler validates, and
Gatekeeper accepts the app. Preserve the submission ID and reviewed log in
release evidence, without credential or private-account details. On failure,
stop; do not disable checks, strip signatures, or fall back to ad-hoc for a
public release. Stapling changes the signed bundle's ticket resources; do not
edit/re-sign its code afterward.

## 3. Make, sign, notarize and staple the final DMG

Use a staging directory containing that stapled app and the Applications
symlink, just as today's `dmg::build` does. The version below is illustrative;
use the workspace version, not tag parsing (slice R owns workflow triggers).

```sh
mkdir -p '/scratch/dmg-stage'
ditto '/scratch/noPlayout.app' '/scratch/dmg-stage/noPlayout.app'
ln -s /Applications '/scratch/dmg-stage/Applications'
hdiutil create -ov -format UDZO -volname noPlayout -srcfolder '/scratch/dmg-stage' '/scratch/noPlayout-0.0.1-arm64.dmg'
codesign --force --timestamp --sign 'Developer ID Application: APPROVED ORGANIZATION (TEAMID)' '/scratch/noPlayout-0.0.1-arm64.dmg'
xcrun notarytool submit '/scratch/noPlayout-0.0.1-arm64.dmg' --keychain-profile 'APPROVED-NOTARY-PROFILE' --wait
xcrun notarytool log 'DMG-SUBMISSION-UUID-FROM-PREVIOUS-COMMAND' --keychain-profile 'APPROVED-NOTARY-PROFILE' '/scratch/dmg-notarization-log.json'
xcrun stapler staple '/scratch/noPlayout-0.0.1-arm64.dmg'
xcrun stapler validate '/scratch/noPlayout-0.0.1-arm64.dmg'
spctl --assess --type open --context context:primary-signature --verbose=4 '/scratch/noPlayout-0.0.1-arm64.dmg'
```

Submit only the final bytes; compute the published checksum **after** stapling.
Mount read-only and verify the inner app again, then test a quarantined,
clean-machine drag-to-Applications installation (including offline launch).
No tag, upload to a release, deployment or public distribution is authorized
by this document. The NDI EULA/branding recheck and licence approval in PLAN
also remain release gates. Rollback before approval is to keep today's
ad-hoc pipeline and not publish the candidate; never silently replace a
publicly signed artifact with an ad-hoc image.
