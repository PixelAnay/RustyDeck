# Performance

Budgets from BLUEPRINT.md section 18.2. Each number must be measured with the script in `tools/perf/` and recorded
here before a release. Unmeasured numbers stay "not measured".

| Metric | Target | Measured | Date | Commit | Device or machine |
|---|---|---|---|---|---|
| Agent binary size (release, stripped) | 15 MB or less per platform | 4.28 MB (met) | 2026-12-15 | 104f9b7+wip | Windows x64 |
| Agent memory, no clients | 20 MB RSS or less | 14.4 MB working set, 6.0 MB private (met) | 2026-12-15 | 104f9b7+wip | Windows 11 dev PC, demo mode, --no-tray, 60 s |
| Agent memory, one panel on the home page | 35 MB RSS or less | 15.1 MB working set, 6.2 MB private (met; one WS client on sys.cpu/mem/net/disk, not a real panel) | 2026-12-15 | 104f9b7+wip | Windows 11 dev PC, demo mode, --no-tray, 60 s |
| Agent CPU, no clients | 0.1 % of one core or less (average over 5 min) | 0.00 % over 60 s (met; 5 min run not done) | 2026-12-15 | 104f9b7+wip | Windows 11 dev PC, demo mode, --no-tray |
| Agent CPU, one panel on the home page | 1 % of one core or less | 0.08 % over 60 s (met) | 2026-12-15 | 104f9b7+wip | Windows 11 dev PC, demo mode, --no-tray |
| Wire traffic, home page | 1 KB/s or less on average | 1.65 KB/s for 4 sys.* topics at 1 s (over; home-page subset not measured) | 2026-12-15 | 104f9b7+wip | Windows 11 dev PC, demo mode, --no-tray |
| Panel core JS (gzip) | 120 KB or less, plus widget chunks | not measured | | | |
| Panel CSS (gzip) | 20 KB or less | not measured | | | |
| Panel cold start to first page (Android 7 mid-range phone) | 1.5 s or less | not measured | | | |
| Panel idle frames (nothing changing) | 0 per second | not measured | | | |
| APK size | 4 MB or less | not measured | | | |

Agent numbers: `powershell tools/perf/agent-idle.ps1 -Exe <release exe> -Seconds 60 [-Client]`. Working set includes shared DLL pages; private bytes are the lower number. Wire traffic is over budget with all four sys.* topics at 1 s. Fix ideas: send only fields that changed (merge patches already skip identical values, so check that float jitter in sys.net/sys.cpu is rounded before diffing), and let the panel subscribe at 2 s for slow topics.
