# Windows code signing (SignPath)

BLUEPRINT M11.4. Status: **not set up**. The exe, the installer and the APK are unsigned (the APK is debug-signed), so
Windows SmartScreen warns and some antivirus programs flag the agent because it can type keys. This document is the
plan for fixing that without paying for a certificate.

## Choice
[SignPath Foundation](https://signpath.org/) signs open-source projects for free with a certificate issued to the
foundation. The conditions that matter for RustyDeck:

- The project is on a public repository with an OSI license (MIT, yes).
- Releases are built by CI from the public source, not on a developer PC. The `release` workflow does this.
- No malware, no bundled unsigned or unsafe third-party binaries, and a privacy statement for any network use
  (`PRIVACY.md`).
- A named project owner approves each signing request.
- The project must say on its download page that signing is provided by SignPath Foundation.

Check the current terms on the SignPath site before applying. They change.

## Steps for the owner
1. Apply at https://signpath.org/apply with the repository URL, the license and a short description. Say that the agent
   types keys and launches programs only by configured action id (links: `SECURITY.md`).
2. After approval, create in SignPath: a project `rustydeck`, a signing policy `release-signing` (requires manual
   approval), and an artifact configuration for the files below.
3. Install the SignPath GitHub app on the repository and note the organization id.
4. Add repository secrets and variables (names are placeholders, nothing is stored in the repository):

   | Name | Kind | Meaning |
   |---|---|---|
   | `SIGNPATH_API_TOKEN` | secret | CI user token |
   | `SIGNPATH_ORGANIZATION_ID` | variable | organization id |
   | `SIGNPATH_PROJECT_SLUG` | variable | `rustydeck` |
   | `SIGNPATH_SIGNING_POLICY_SLUG` | variable | `release-signing` |

5. Add a job to `.github/workflows/release.yml` between `package` and `sign`, using the pinned
   `signpath/github-action-submit-signing-request` action. It uploads the unsigned artifact (the
   exe, and the installer once it is built in CI), waits for the signed one and downloads it over the original. Sign the
   exe first, then build the installer from the signed exe, then sign the installer.
6. Keep minisign: Authenticode signs for Windows, minisign signs for the self-updater. Both are needed. The
   `.minisig` files are made after Authenticode signing, because signing changes the bytes.

## Artifact configuration (SignPath)
Sign `rustydeck-agent.exe` (inside the zip and the bare exe used by self-update) and `rustydeck-<version>-setup.exe`
with Authenticode, SHA-256 digest, timestamped. Do not sign the APK with SignPath: Android uses its own key.

## What stays open
- The permanent Android release key (BLUEPRINT M4.13) is separate: generate it once, back it up offline, and store it
  as CI secrets. Losing it blocks app updates for everyone.
- macOS notarization needs a paid Apple Developer account. macOS is deferred.
- Until SignPath approves the project, tell users to check `SHA256SUMS.txt`, the `.minisig` files and the build
  attestation (`gh attestation verify`), which are in place.
