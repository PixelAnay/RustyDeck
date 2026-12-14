# ADR 0002: Runtime behavior, defaults and project decisions

Status: accepted. Covers decisions D-011 to D-019 from BLUEPRINT.md section 21.

## Context
After the stack was chosen (ADR 0001), the project needed rules for resource use, widget scope, editing behavior,
ports, platform order, signing, license and identity.

## Decision
| Id | Decision |
|---|---|
| D-011 | Sources are demand-driven. Base system metrics run at 1 Hz while any client is connected. |
| D-012 | Presets replace near-duplicate widgets (metric, action-grid, audio-mixer, timer). |
| D-013 | Edits apply instantly, with undo and history. There is no Save and Restart step. |
| D-014 | Default ports are 47600 (local) and 47601 (Wi-Fi). |
| D-015 | There is no iOS app in v1. The browser panel covers iOS. |
| D-016 | Release manifests are signed with minisign. |
| D-017 | The license is MIT. |
| D-018 | The Android package id is `com.projectfuel.rustydeck`. |
| D-019 | Windows comes first, then Linux. macOS is deferred. |

## Consequences
- Idle CPU and battery stay low. Charts have history when a page opens.
- About 60 built-in widgets plus plugins cover the 163 PhoneBox widget types.
- Users never lose work to a missing save. History storage needs a size limit.
- The ports do not clash with PhoneBox (8765, 8766) during migration. The current agent scaffold still defaults to
  7878 until the listeners from BLUEPRINT.md section 8 land.
- A tampered release is detectable even when its SHA-256 file is replaced too.
- The package id cannot change after publishing.
- macOS adapters, menu bar, dmg and notarization wait until Windows and Linux work.
