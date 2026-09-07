# QuickJS host campaign results

Configuration: 20 paired processes per case, 600 measured operations per process, 100 warm-up operations. Solid 1.9.13; QuickJS 2025-09-13 release -2; stack ceiling 2097152 bytes. CPU: Intel(R) Core(TM) i7-8665U CPU @ 1.90GHz. Memory instrumentation: False.

Ratios are native / Solid; lower is better. Confidence intervals resample process pairs within seed strata (10,000 draws). UI results are property completion, not presentation. App operations are frames.

| Case | CPU/op Solid → native (µs) | CPU ratio [95% CI] | Transaction p95 Solid → native (µs) | UI p95 Solid → native (µs) |
| --- | --- | --- | --- | --- |
| select/1000 replay | 78.51 → 71.21 | 0.92 [0.89, 0.94] | 88.93 → 79.73 | 84.49 → 76.43 |
| filter/1000 replay | 1012.55 → 973.33 | 0.96 [0.95, 0.99] | 2009.64 → 1978.34 | 1906.41 → 1888.92 |
| partial/1000 replay | 35.80 → 35.14 | 0.89 [0.86, 0.97] | 42.66 → 43.76 | 38.42 → 39.40 |

| Case | Observer p95 Solid → native (µs) | Admission p95 Solid → native (µs) | Total CPU/op including UI Solid → native (µs) |
| --- | --- | --- | --- |
| select/1000 | — → — | 0.04 → 0.04 | 118.13 → 110.59 |
| filter/1000 | — → — | 0.06 → 0.06 | 1092.29 → 1051.93 |
| partial/1000 | — → — | 0.05 → 0.05 | 98.58 → 98.28 |

## Raw data and tail samples

See the corresponding archived `manifest.json` via [the artifact index](ARTIFACTS.md) for each compressed `.jsonl.gz` raw file, command line, input masks and identity hashes. Failed pilot runs are separate artifacts, not exclusions from these paired runs. The p95 column is the median of per-run p95 values; no unrelated cases are pooled.
- select/1000: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
- filter/1000: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
- partial/1000: completed samples {'solid': 12000, 'native': 12000}; p99 eligible by count (correlation still applies).
