# Code signing

Without signing, Editify still works, but the first launch shows a warning:

- **macOS:** "Apple could not verify Editify…". The user opens it once from System Settings → Privacy & Security → **Open Anyway**. The app is signed *ad hoc* (the whole bundle is sealed), so macOS offers that button instead of saying the download is damaged.
- **Windows:** SmartScreen shows "Windows protected your PC". The user clicks **More info → Run anyway**.

The build is ready for real signing: add the secrets below to the GitHub repository (Settings → Secrets and variables → Actions) and CI signs every build. Nothing else changes.

## macOS: Developer ID + notarization

Needs the Apple Developer Program (individual or company; about $99 a year, check Apple's current price).

1. In Xcode or on developer.apple.com create a **Developer ID Application** certificate. Export it from Keychain Access as a `.p12` with a password.
2. Create an **app-specific password** for your Apple ID at appleid.apple.com.
3. Add these secrets:

| Secret | Value |
|---|---|
| `MACOS_CERTIFICATE` | the `.p12` file as base64: `base64 -i cert.p12 \| pbcopy` |
| `MACOS_CERTIFICATE_PASSWORD` | the `.p12` password |
| `MACOS_SIGNING_IDENTITY` | e.g. `Developer ID Application: Your Name (TEAMID)` |
| `APPLE_ID` | your Apple ID e-mail |
| `APPLE_TEAM_ID` | the 10-character team ID |
| `APPLE_APP_PASSWORD` | the app-specific password |

With all six, `scripts/package-macos.sh` signs ffmpeg, ffprobe and the app with the hardened runtime (`packaging/entitlements.plist` allows the microphone), signs the DMG, sends it to Apple's notary service and staples the ticket. The app then opens with no warning. With only the first three it's signed but not notarized, which still warns.

Locally: `MACOS_SIGNING_IDENTITY="Developer ID Application: …" ./scripts/package-macos.sh` (plus the three `APPLE_*` variables to notarize).

## Windows

Two ways:

- **A certificate as a `.pfx` file** (OV or EV code signing certificate). Add `WINDOWS_CERTIFICATE` (the `.pfx` as base64: `[Convert]::ToBase64String([IO.File]::ReadAllBytes("cert.pfx"))`) and `WINDOWS_CERTIFICATE_PASSWORD`. `scripts/package-windows.ps1` then signs `Editify.exe` (inside the installer and the zip) and the installer with SHA-256 and a timestamp.
  Note: since 2023, certificate authorities must keep new code-signing keys on hardware tokens or in cloud HSMs, so most new certificates **can't** be exported as a `.pfx`. Check before buying.
- **A cloud signing service** (Microsoft's Azure Trusted Signing, or a CA's cloud signing such as SSL.com eSigner / DigiCert KeyLocker). These are usually the cheapest and fit CI, but each has its own sign step; the `Sign-File` function in `scripts/package-windows.ps1` is the one place to change.

An OV certificate removes "unknown publisher", but SmartScreen may still warn until the app has built up download reputation; EV certificates and Trusted Signing get past it sooner.

## Checking a build

```bash
codesign --verify --deep --strict --verbose=2 /Volumes/Editify/Editify.app
spctl --assess --type execute -vv /Volumes/Editify/Editify.app   # "accepted" only when notarized
```

On Windows: right-click the exe → Properties → Digital Signatures.
