# QuickJS host campaign results

Configuration: 20 paired processes per case, 600 measured operations per process, 100 warm-up operations. Solid 1.9.13; QuickJS 2025-09-13 release -2; stack ceiling 2097152 bytes. CPU: Intel(R) Core(TM) i7-8665U CPU @ 1.90GHz. Memory instrumentation: False.

Ratios are native / Solid; lower is better. Confidence intervals resample process pairs within seed strata (10,000 draws). UI results are property completion, not presentation. App operations are frames.

Quiet whole-window CPU includes frame/tick/render and driver work. No per-operation latency timestamps are collected.

| Case | Whole-window CPU/op Solid → native (µs) | CPU ratio [95% CI] |
| --- | --- | --- |
| fanout/128 replay | 1819.80 → 1053.75 | 0.58 [0.58, 0.59] |
| chain/128 replay | 866.14 → 556.71 | 0.64 [0.63, 0.66] |
| diamond/1 replay | 44.32 → 27.19 | 0.63 [0.58, 0.69] |
| equality/128 replay | 1330.62 → 687.21 | 0.54 [0.50, 0.58] |
| unchanged/128 replay | 2.13 → 2.00 | 0.95 [0.83, 1.32] |
| untracked/128 replay | 42.54 → 40.01 | 0.98 [0.90, 1.06] |
| inactive/128 replay | 2.83 → 2.54 | 1.07 [0.77, 1.29] |
| batch/128 replay | 1996.44 → 1115.31 | 0.55 [0.54, 0.57] |
| branch/128 replay | 1633.08 → 852.99 | 0.53 [0.48, 0.59] |
| expensive/128 replay | 7190.77 → 6394.31 | 0.89 [0.87, 0.91] |
| list/100 replay | 1312.15 → 1329.53 | 1.00 [0.98, 1.04] |
| list/1000 replay | 1474.78 → 1534.74 | 1.03 [1.01, 1.06] |
| list/5000 replay | 2643.56 → 2694.30 | 1.03 [0.99, 1.08] |
| store/1000 replay | 9061.53 → 9425.76 | 1.03 [1.02, 1.05] |
| churn/128 replay | 4392.84 → 3432.89 | 0.78 [0.75, 0.79] |
| hero-main/1 app | 130.58 → 126.06 | 0.96 [0.93, 1.00] |
| note-main/1 app | 1108.91 → 1170.18 | 1.03 [1.00, 1.06] |
| note-edit/1 app | 8008.01 → 7723.81 | 0.95 [0.93, 0.98] |
| select/1000 replay | 115.95 → 106.88 | 0.92 [0.90, 1.00] |
| filter/1000 replay | 1059.39 → 1055.01 | 0.99 [0.97, 1.01] |
| partial/1000 replay | 88.40 → 84.55 | 0.99 [0.95, 1.05] |

## Raw data and tail samples

See the corresponding archived `manifest.json` via [the artifact index](ARTIFACTS.md) for each compressed `.jsonl.gz` raw file, command line, input masks and identity hashes. Failed pilot runs are separate artifacts, not exclusions from these paired runs. No unrelated cases are pooled.
