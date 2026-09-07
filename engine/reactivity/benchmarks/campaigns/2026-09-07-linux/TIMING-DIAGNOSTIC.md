# QuickJS host campaign results

Configuration: 20 paired processes per case, 600 measured operations per process, 100 warm-up operations. Solid 1.9.13; QuickJS 2025-09-13 release -2; stack ceiling 2097152 bytes. CPU: Intel(R) Core(TM) i7-8665U CPU @ 1.90GHz. Memory instrumentation: False.

Ratios are native / Solid; lower is better. Confidence intervals resample process pairs within seed strata (10,000 draws). UI results are property completion, not presentation. App operations are frames.

| Case | CPU/op Solid → native (µs) | CPU ratio [95% CI] | Transaction p95 Solid → native (µs) | UI p95 Solid → native (µs) |
| --- | --- | --- | --- | --- |
| fanout/128 replay | 2344.80 → 1369.07 | 0.59 [0.56, 0.62] | 3099.20 → 1832.24 | — → — |
| chain/128 replay | 941.68 → 589.60 | 0.64 [0.62, 0.67] | 1410.33 → 923.85 | — → — |
| diamond/1 replay | 40.06 → 25.21 | 0.65 [0.60, 0.68] | 57.35 → 35.31 | — → — |
| equality/128 replay | 1337.24 → 725.21 | 0.52 [0.50, 0.55] | — → — | — → — |
| unchanged/128 replay | 2.16 → 2.29 | 1.03 [0.94, 1.17] | — → — | — → — |
| untracked/128 replay | 37.12 → 38.12 | 1.01 [0.88, 1.13] | — → — | — → — |
| inactive/128 replay | 2.51 → 2.79 | 1.17 [0.96, 1.26] | — → — | — → — |
| batch/128 replay | 2396.32 → 1370.10 | 0.56 [0.54, 0.59] | 3403.30 → 2063.38 | — → — |
| branch/128 replay | 1560.86 → 890.72 | 0.57 [0.55, 0.59] | 2649.04 → 1557.91 | — → — |
| expensive/128 replay | 7282.41 → 6448.74 | 0.88 [0.85, 0.90] | 10486.95 → 9135.97 | — → — |
| list/100 replay | 1194.01 → 1199.12 | 1.01 [0.97, 1.04] | 2607.91 → 2642.09 | 2448.97 → 2455.91 |
| list/1000 replay | 1714.36 → 1672.86 | 0.98 [0.94, 1.02] | 3984.28 → 3960.75 | 3751.90 → 3707.77 |
| list/5000 replay | 2520.80 → 2545.54 | 1.01 [0.99, 1.03] | 7852.66 → 7890.92 | 7698.12 → 7723.62 |
| store/1000 replay | 8703.45 → 8997.59 | 1.05 [1.02, 1.10] | 23036.07 → 24364.68 | 22912.96 → 24274.43 |
| churn/128 replay | 4385.46 → 3282.72 | 0.76 [0.74, 0.78] | 2745.81 → 1696.21 | — → — |
| hero-main/1 app | 55.48 → 49.43 | 0.91 [0.88, 0.96] | 85.10 → 73.76 | 444.75 → 388.01 |
| note-main/1 app | 1161.58 → 1088.91 | 0.97 [0.93, 1.00] | 10822.38 → 10336.30 | 16708.20 → 14607.54 |

| Case | Observer p95 Solid → native (µs) | Admission p95 Solid → native (µs) | Total CPU/op including UI Solid → native (µs) |
| --- | --- | --- | --- |
| fanout/128 | 3082.39 → 1820.44 | 0.08 → 0.08 | 2359.43 → 1381.90 |
| chain/128 | 1397.22 → 913.47 | 0.07 → 0.06 | 951.26 → 597.19 |
| diamond/1 | 51.47 → 30.38 | 0.05 → 0.04 | 45.39 → 30.08 |
| equality/128 | — → — | 0.07 → 0.07 | 1348.25 → 733.67 |
| unchanged/128 | — → — | 0.03 → 0.04 | 5.98 → 6.36 |
| untracked/128 | — → — | 0.04 → 0.04 | 42.26 → 43.59 |
| inactive/128 | — → — | 0.04 → 0.04 | 6.80 → 7.28 |
| batch/128 | 3387.56 → 2047.34 | 0.08 → 0.07 | 2409.60 → 1381.21 |
| branch/128 | 2754.70 → 1636.11 | 0.06 → 0.07 | 1571.41 → 899.18 |
| expensive/128 | 10473.83 → 9123.81 | 0.07 → 0.07 | 7296.75 → 6462.20 |
| list/100 | — → — | 0.07 → 0.08 | 1328.96 → 1338.88 |
| list/1000 | — → — | 0.10 → 0.11 | 1881.81 → 1838.99 |
| list/5000 | — → — | 0.08 → 0.09 | 2673.61 → 2703.58 |
| store/1000 | — → — | 0.08 → 0.08 | 8856.33 → 9155.19 |
| churn/128 | 2725.75 → 1684.54 | 0.07 → 0.07 | 4398.39 → 3294.44 |
| hero-main/1 | — → — | 0.06 → 0.06 | 143.49 → 132.79 |
| note-main/1 | — → — | 0.07 → 0.07 | 1348.27 → 1270.72 |

## Raw data and tail samples

See the corresponding archived `manifest.json` via [the artifact index](ARTIFACTS.md) for each compressed `.jsonl.gz` raw file, command line, input masks and identity hashes. Failed pilot runs are separate artifacts, not exclusions from these paired runs. The p95 column is the median of per-run p95 values; no unrelated cases are pooled.
- fanout/128: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
- chain/128: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
- diamond/1: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
- equality/128: completed samples {'solid': 0, 'native': 0}; p99 insufficient sample count; do not publish as a tail estimate.
- unchanged/128: completed samples {'solid': 0, 'native': 0}; p99 insufficient sample count; do not publish as a tail estimate.
- untracked/128: completed samples {'solid': 0, 'native': 0}; p99 insufficient sample count; do not publish as a tail estimate.
- inactive/128: completed samples {'solid': 0, 'native': 0}; p99 insufficient sample count; do not publish as a tail estimate.
- batch/128: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
- branch/128: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
- expensive/128: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
- list/100: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
- list/1000: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
- list/5000: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
- store/1000: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
- churn/128: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
- hero-main/1: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
- note-main/1: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
