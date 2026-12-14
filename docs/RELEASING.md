# Releasing RustyDeck

Windows x64 only. Linux and macOS come later. The 0.1.0 release is the MVP (BLUEPRINT M4.13): the agent, the panel,
the editor and a test APK, USB only.

## Cut a release

1. Set the version in the workspace `Cargo.toml` (`[workspace.package] version`). The packaging script reads it from
   there. Keep `versionName` in `android/app/build.gradle.kts` the same.
2. Run the checks: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`,
   `cargo fmt --all --check`, and in `web/` `pnpm build`, `pnpm check`, `pnpm test`.
3. Build locally:
   ```powershell
   .\tools\release\package.ps1      # builds everything, writes dist/
   .\tools\release\smoke.ps1        # starts the packaged exe on port 47690 and checks it
   ```
   `package.ps1` needs Rust, Node 22, pnpm, a JDK 17 and the Android SDK. It uses `JAVA_HOME` and `ANDROID_HOME` if
   set. Pass `-SkipAndroid` to leave out the APK.
   Output in `dist/` (git-ignored): `rustydeck-<version>-windows-x64/`, `rustydeck-<version>-windows-x64.zip` and
   `SHA256SUMS.txt` (zip and APK).
4. Do the manual checks below on real hardware.
5. Push a tag `v<version>`, or run the `release` workflow by hand with the tag as input. The workflow builds the same
   package on `windows-latest`, runs the smoke test, uploads the artifact and creates a **draft** release.
6. Open the draft on GitHub, check the files against `SHA256SUMS.txt`, write the notes, and publish it yourself.
   The workflow never publishes.

## Checked by the scripts

- Build of panel, editor, agent (release) and APK, with the frozen web lockfile.
- The packaged exe starts with `--demo --no-tray` and no `--panel-dir` or `--editor-dir`, then `/healthz`,
  `/panel/index.html` and `/editor/index.html` return 200 and `/api/diagnostics` without credentials returns 401.

## Checked by hand

- The exe starts by double-click, the tray icon appears, **Open editor** opens the editor and saving a layout works.
- The APK installs on a real phone, links over USB, shows live data and a button tap reaches the PC.
- Unplug and replug re-links by itself.
- The exe still starts on a PC with a different user and an empty config folder.
- Antivirus and SmartScreen behavior on a second PC.

## Not done

- **No code signing.** The exe is unsigned. Windows SmartScreen will warn ("More info", "Run anyway"). Expect antivirus
  false positives for an unsigned Rust binary that types keys.
- **The APK is debug-signed.** The release build type is also signed with the debug key, and no release keystore
  exists. A debug-signed APK is for testing. Updating later to a properly signed APK needs an uninstall first. Creating
  and backing up the permanent keystore is still open (BLUEPRINT risk table, M4.13).
- **No installer** (MSI, MSIX, winget, Scoop). The package is a zip you unpack.
- **No minisign signature or provenance attestation** (BLUEPRINT M11.1). Only SHA-256 sums.
- **No auto-update.** Users download the next zip.
- The workflow has not run on GitHub yet.
