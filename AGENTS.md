# Working on Studio Record (for coding agents)

Studio Record is a macOS lecture studio in Rust (egui/eframe). This
repository, **github.com/mbkaufman-ctrl/studio-record**, is the only home of
the code. Every merge into `main` becomes a signed release within about 10
minutes, and every installed copy offers it as an in-app update. So `main`
must always work.

## How to make a change

1. Start from the latest `main`: `git checkout main && git pull`.
2. Create a branch named for the change, e.g. `design/settings-spacing`.
3. Make the change in small, focused commits. Write messages in the existing
   style: one imperative English sentence saying what the user gets, such as
   "Keep studio controls expanded when the panel is narrow".
4. Before pushing, both of these must pass:
   ```bash
   cargo build --release --locked
   cargo test --release --locked
   ```
5. Push the branch to `origin`, which is this repository and not a fork, and
   open a pull request into `main`.
6. Wait for the **Build and test (macOS)** check. Merge only when it's green,
   with a merge commit. If it fails, read the log, fix it on the branch, and
   push again. Never merge a red check.

Never push directly to `main`. Never force-push `main`.

## Don't touch without the owner (MB)

These run the signing, release and update machinery. A mistake here can stop
updates from reaching installed apps:

- `.github/workflows/`: CI and the release pipeline.
- Version numbers in `Cargo.toml` or `Info.plist`. Releases number themselves.
- `scripts/bundle-macos.sh`, `scripts/ci-*.sh`, `scripts/make-dmg.sh`,
  `scripts/sparkle-public-key.sh`.
- The `SU…` keys and `CFBundleIdentifier` in `packaging/macos/Info.plist`, and
  `packaging/macos/entitlements.plist`.
- `src/updater.rs`.
- Generated icon files in `packaging/macos/icon/`. To change the icon, replace
  `source.*` and run `scripts/make-app-icon.sh` (see RELEASING.md).

If a design change seems to need one of these, stop and ask instead.

## Design changes

- Every visible string is English in the code and translated in `src/i18n.rs`.
  Add the Hebrew for any new string, and check the layout in Hebrew too
  (right to left).
- Toolbar captions must never be cut off. The test
  `toolbar_captions_are_never_cut_off` checks this.
- Check light and dark mode.
- `studio-record --screenshot out.png` renders the main window without a
  camera, which is useful for before and after comparisons.

See RELEASING.md for how releases and updates work.
