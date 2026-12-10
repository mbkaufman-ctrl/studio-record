# Releasing Studio Record

Every push to `main` ships a release, and every installed copy of Studio
Record offers it as an update. Nobody edits a version number by hand, and nobody
reinstalls.

```
pull request ──► CI: build + test on a Mac (must pass)
      │
   merge to main
      │
      ▼
Release workflow ──► test ──► version 0.3.<run> ──► build with Sparkle + sign
                 ──► notarize with Apple + staple ──► zip ──► EdDSA-sign the zip
                 ──► Studio-Record.dmg ──► sign + notarize + staple the dmg
                 ──► GitHub Release v0.3.<run> + appcast.xml
                                                  │
Studio Record (every 4 hours, or Check for updates… in the menu bar)
                 ──► reads releases/latest/download/appcast.xml
                 ──► "A new version is available" ──► Install and Relaunch
```

Changes that only touch Markdown files or `shots/` don't trigger a release.

## How updates behave in the app

- Studio Record checks every 4 hours. **Check for updates…** in the menu-bar
  menu checks right away.
- Updates come from [Sparkle](https://sparkle-project.org). Before installing,
  Sparkle verifies the download against the EdDSA public key built into the
  installed app, and the new app must carry a valid code signature.
- **A lecture is never interrupted.** While recording, finishing a recording or
  live, scheduled checks are skipped, so no update window appears on a shared
  screen. An update the user has already accepted waits and installs once the
  studio is idle, after settings are saved.
- Only builds made by the release workflow include the updater. Development
  builds and `cargo run` don't, so the menu item isn't shown there.

### The first install

The installer link always points to the newest release:
https://github.com/mbkaufman-ctrl/studio-record/releases/latest/download/Studio-Record.dmg

Open it and drag Studio Record onto Applications **before** opening the app.
An app opened straight from Downloads runs from a temporary read-only copy
(App Translocation), and updates can't replace it there.

Versions before the updater (v0.2.x, and development builds such as
"Studio Record Development") can't update themselves. Install from the link
above once. From then on every release arrives in the app.

Each release publishes:

| File | For |
|---|---|
| `Studio-Record.dmg` | First install: drag to Applications. Signed, notarized, stapled. |
| `Studio-Record-v….zip` | In-app updates (Sparkle). |
| `appcast.xml` | The update feed installed apps read. |
| `*.sha256` | Checksums. |

Every pull request's CI run also builds the installer (ad-hoc signed) as a
downloadable artifact, **Studio-Record-dmg-preview**, to try before merging.
macOS asks again for camera, microphone and screen permission the first
time, because the bundle differs from a development build.

## Versions

`MAJOR.MINOR` comes from `Cargo.toml`. `PATCH` is the release workflow's run
number, so each release is higher than the one before. To start a new series,
change `Cargo.toml` to `0.4.0` in a pull request. Later releases are then
numbered `0.4.<run>`.

## One-time setup: signing secrets

The release workflow needs six repository secrets. Add them under
**Settings → Secrets and variables → Actions → New repository secret**. Forks
never receive them, so a fork can't publish a signed build.

### 1. Developer ID certificate → `MACOS_CERT_P12_BASE64`, `MACOS_CERT_PASSWORD`

1. Open **Keychain Access** and go to **login → My Certificates**.
2. Right-click **Developer ID Application: … (94M85M2ZV6)** and choose
   **Export…**. Save it as `studio-record.p12` and choose a strong export
   password.
3. Put the file on the clipboard as base64, then paste it as the secret value:
   ```bash
   base64 -i studio-record.p12 | pbcopy
   ```
4. Save the export password as `MACOS_CERT_PASSWORD`.
5. Delete the `.p12` file afterwards.

### 2. App Store Connect API key → `APPLE_API_KEY_P8`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER_ID`

1. Go to [App Store Connect → Users and Access → Integrations → Team Keys](https://appstoreconnect.apple.com/access/integrations/api).
2. Generate a key named "Studio Record CI" with the **Developer** role.
3. Download `AuthKey_XXXXXXXXXX.p8`. Apple only lets you download it once.
4. Set the three secrets:
   - `APPLE_API_KEY_P8`: the whole file contents (`pbcopy < AuthKey_XXXXXXXXXX.p8`)
   - `APPLE_API_KEY_ID`: the Key ID column
   - `APPLE_API_ISSUER_ID`: the Issuer ID shown above the list

### 3. Sparkle update key → `SPARKLE_ED_PRIVATE_KEY`

Every update is signed with this key, and every installed copy checks updates
against its public half. **Keep a backup.** The workflow derives the public key
from this secret on its own.

1. Download `Sparkle-2.10.1.tar.xz` from
   [Sparkle's releases](https://github.com/sparkle-project/Sparkle/releases/tag/2.10.1)
   and extract it.
2. Create the key. It's stored in your login keychain, which is your backup:
   ```bash
   ./bin/generate_keys
   ```
3. Export it, then put it on the clipboard and paste it as the secret value:
   ```bash
   ./bin/generate_keys -x sparkle-private-key.txt
   pbcopy < sparkle-private-key.txt
   ```
4. Delete `sparkle-private-key.txt`.

If this key is ever lost, installed copies still accept updates signed with the
same Developer ID certificate. Sparkle accepts either check. Don't rotate the key
casually, though.

Or, from the repo folder with the GitHub CLI (each command prompts for the
value or reads the file):

```bash
gh secret set MACOS_CERT_P12_BASE64 < <(base64 -i studio-record.p12)
gh secret set MACOS_CERT_PASSWORD
gh secret set APPLE_API_KEY_P8 < AuthKey_XXXXXXXXXX.p8
gh secret set APPLE_API_KEY_ID
gh secret set APPLE_API_ISSUER_ID
gh secret set SPARKLE_ED_PRIVATE_KEY < sparkle-private-key.txt
```

## Re-running or releasing by hand

**Actions → Release → Run workflow** builds and publishes the current `main`
with a new version number.

## When a release fails

Open the failed run under **Actions**. The step that failed tells you where:

| Step | Usual cause |
|---|---|
| Test | A test broke. Fix it in a pull request. |
| Import Developer ID certificate | Wrong `.p12` or password, or the certificate has expired. |
| Notarize and staple | API key revoked, or Apple rejected the build. Read Apple's report with the submission ID from the log: `xcrun notarytool log <id> --key AuthKey_XXXXXXXXXX.p8 --key-id <key id> --issuer <issuer id>` |
| Fetch Sparkle | Download failed or the checksum changed. Never skip the checksum. |
| Derive the update public key | `SPARKLE_ED_PRIVATE_KEY` is missing or isn't a `generate_keys -x` export. |
| Build, sign and notarize the installer | `dmgbuild` failed, or Apple rejected the disk image. Read the notarization log as above. |
| Publish GitHub Release | A release with that version already exists. Start a new run to get a new number. Re-running an old run is refused once a newer release exists. A draft left over from a failed run can be deleted. |

## Changing the app icon

Replace `packaging/macos/icon/source.*` with a square, opaque image (1024 px or
larger). Then run `scripts/make-app-icon.sh` on a Mac with Xcode 26 or later
and commit what it writes in `packaging/macos/icon/`. Leave the corners square:
macOS 26 and later round them, and put an already-rounded icon on a grey
tile. Releases use the committed files, so CI doesn't need Xcode's `actool`.
The menu-bar item is separate and stays as it is.

## Updating dmgbuild

Change the versions and `--hash` values in `scripts/dmg-requirements.txt`.
Each wheel's sha256 is listed under "Download files" on pypi.org. The window
layout lives in `packaging/macos/dmg-settings.py`.

## Updating Sparkle

Change `SPARKLE_VERSION` and `SPARKLE_SHA256` in `.github/workflows/release.yml`.
The checksum is listed next to the asset on Sparkle's release page.
