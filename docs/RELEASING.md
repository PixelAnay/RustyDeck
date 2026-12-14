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
   Output in `dist/` (git-ignored): `rustydeck-<version>-windows-x64/`, `rustydeck-<version>-windows-x64.zip`, the bare
   `rustydeck-agent-windows-x64.exe` (the self-update asset) and `SHA256SUMS.txt` (zip, exe and APK).
4. Do the manual checks below on real hardware.
5. Push a tag `v<version>`, or run the `release` workflow by hand with the tag as input. The workflow builds the same
   package on `windows-latest`, runs the smoke test, writes `latest.json`, signs the files, attests provenance and creates a **draft** release
   (see Signing and attestation).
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

## Signing and attestation

Three layers, all in the `release` workflow. The workflow still only creates a **draft**.

| Layer | What it gives | Where |
|---|---|---|
| `SHA256SUMS.txt` | Detects a damaged download. The draft job checks the files against it before creating the release | `package.ps1` |
| minisign `.minisig` per file | Proves the file came from the holder of the project key. The self-updater needs this | `tools/release/sign.ps1` (job `sign`) |
| Build provenance attestation | Proves which workflow and commit built the file. `gh attestation verify <file> --repo PixelAnay/RustyDeck` | `actions/attest-build-provenance` (job `sign`) |

Files signed: the zip, the APK, `rustydeck-agent-windows-x64.exe`, `SHA256SUMS.txt` and `latest.json`.

### One-time setup of the minisign key
1. On a trusted PC: `cargo install rsign2 --version =0.6.7 --locked`, then `rsign generate -p minisign.pub -s minisign.key`.
   Use a password.
2. Store the **text of `minisign.key`** as repository secret `MINISIGN_SECRET_KEY` and the password as
   `MINISIGN_PASSWORD`. These are placeholder names that the workflow already reads. For extra protection, put them
   in an environment named `release-signing` (the `sign` job uses it) and require a reviewer there.
3. Back up `minisign.key` offline. Never commit it. `minisign.pub` is public.
4. Copy the base64 line of `minisign.pub` (the second line, starting with `RW`) into `PUBLIC_KEY` in
   `crates/rd-update/src/lib.rs`, and publish it in the release notes. Until this is done, the agent refuses every update.
5. Without `MINISIGN_SECRET_KEY` the workflow logs a warning and the draft has no `.minisig` files. Before publishing,
   run `./tools/release/sign.ps1 -Require` locally or check that the draft has them.

### Verify a download
```powershell
minisign -Vm rustydeck-agent-windows-x64.exe -P <public key>
gh attestation verify rustydeck-agent-windows-x64.exe --repo PixelAnay/RustyDeck
```

## Update manifest

`tools/release/make-manifest.ps1 -Tag v0.2.0` writes `dist/latest.json` (version, notes, the exe URL, its SHA-256 and size).
`rustydeck-agent --update` reads `https://github.com/PixelAnay/RustyDeck/releases/latest/download/latest.json` and
`latest.json.minisig`. GitHub's "latest" link points at the newest **published** release, so a draft is never offered.
Details: [SECURITY.md](../SECURITY.md), crate `rd-update`.

## Install on your own PC

```powershell
.\tools\release\update-local.ps1              # rebuild, stop the installed agent, copy, restart
.\tools\release\update-local.ps1 -SkipBuild   # reuse dist/
```
It installs to `%LOCALAPPDATA%\Programs\RustyDeck` and never touches `%APPDATA%\RustyDeck` (settings, devices).

## Installer

`tools/installer/rustydeck.iss` (Inno Setup 6) builds a per-user installer with no admin prompt: Start menu entries,
an optional desktop shortcut, an optional "start when I sign in" task, and an uninstaller that stops the agent and keeps
your settings. Build it after `package.ps1`:

```powershell
.\tools\installer\build.ps1     # needs Inno Setup 6 (iscc.exe); writes dist\rustydeck-<version>-setup.exe
```
The installer has no icon on purpose (the project has no logo yet). It is not in the release workflow yet: Inno Setup is
not preinstalled on every runner and the exe should be Authenticode-signed first (docs/SIGNING.md).

## Pages demo

`.github/workflows/pages-demo.yml` (manual) builds the panel and publishes it to GitHub Pages with the panel's `?demo`
transport: invented data, no agent. Set Settings > Pages > Source to "GitHub Actions" first.

## Not done

- **No Authenticode code signing** (docs/SIGNING.md). SmartScreen warns. Expect antivirus false positives.
- **The APK is debug-signed.** The release build type is also signed with the debug key, and no release keystore
  exists. Updating later to a properly signed APK needs an uninstall first.
- **The installer, signing job and Pages workflow have never run.** The workflow YAML parses, the scripts parse, the
  manifest script was run on sample data, and `rd-update` has tests with generated minisign keys. Nothing was run on
  GitHub, and `rsign` signing was not run against a real key.
- **Self-update replaces the agent exe only**, not `panel\` and `editor\`. A release that changes the panel needs the zip
  or the installer.
- **No daily background update check.** Updating is `rustydeck-agent --update` (BLUEPRINT 18.5 planned an opt-out
  daily check; it is opt-in and manual for now).
- **Phone app update over Wi-Fi** (M11.2, second half) is not built.
- Windows ARM, Linux and macOS artifacts are deferred.