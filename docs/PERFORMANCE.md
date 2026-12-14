# Performance

Budgets from BLUEPRINT.md section 18.2. Each number must be measured with the script in `tools/perf/` and recorded
here before a release. Unmeasured numbers stay "not measured".

| Metric | Target | Measured | Date | Commit | Device or machine |
|---|---|---|---|---|---|
| Agent binary size (release, stripped) | 15 MB or less per platform | not measured | | | |
| Agent memory, no clients | 20 MB RSS or less | not measured | | | |
| Agent memory, one panel on the home page | 35 MB RSS or less | not measured | | | |
| Agent CPU, no clients | 0.1 % of one core or less (average over 5 min) | not measured | | | |
| Agent CPU, one panel on the home page | 1 % of one core or less | not measured | | | |
| Wire traffic, home page | 1 KB/s or less on average | not measured | | | |
| Panel core JS (gzip) | 120 KB or less, plus widget chunks | not measured | | | |
| Panel CSS (gzip) | 20 KB or less | not measured | | | |
| Panel cold start to first page (Android 7 mid-range phone) | 1.5 s or less | not measured | | | |
| Panel idle frames (nothing changing) | 0 per second | not measured | | | |
| APK size | 4 MB or less | not measured | | | |
