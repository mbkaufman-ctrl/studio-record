# Releasing Studio Record

Every push to `main` ships a release. Nobody edits a version number by hand.

```
pull request ──► CI: build + test on a Mac (must pass)
      │
   merge to main
      │
      ▼
Release workflow ──► test ──► version 0.3.<run> ──► build + sign (Developer ID)
                 ──► notarize with Apple + staple ──► GitHub Release v0.3.<run>
```

Changes that only touch Markdown files or `shots/` don't trigger a release.

## Versions

`MAJOR.MINOR` comes from `Cargo.toml`. `PATCH` is the release workflow's run
number, so each release is higher than the one before. To start a new series,
change `Cargo.toml` to `0.4.0` in a pull request. Later releases are then
numbered `0.4.<run>`.

## One-time setup: signing secrets

The release workflow needs five repository secrets. Add them under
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

Or, from the repo folder with the GitHub CLI (each command prompts for the
value or reads the file):

```bash
gh secret set MACOS_CERT_P12_BASE64 < <(base64 -i studio-record.p12)
gh secret set MACOS_CERT_PASSWORD
gh secret set APPLE_API_KEY_P8 < AuthKey_XXXXXXXXXX.p8
gh secret set APPLE_API_KEY_ID
gh secret set APPLE_API_ISSUER_ID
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
| Publish GitHub Release | A release with that version already exists. Start a new run to get a new number. Re-running an old run is refused once a newer release exists. |
