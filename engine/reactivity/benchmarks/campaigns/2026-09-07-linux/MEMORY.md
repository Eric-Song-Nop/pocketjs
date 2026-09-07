# QuickJS host campaign results

Configuration: 20 paired processes per case, 600 measured operations per process, 100 warm-up operations. Solid 1.9.13; QuickJS 2025-09-13 release -2; stack ceiling 2097152 bytes. CPU: Intel(R) Core(TM) i7-8665U CPU @ 1.90GHz. Memory instrumentation: True.

Ratios are native / Solid; lower is better. Confidence intervals resample process pairs within seed strata (10,000 draws). UI results are property completion, not presentation. App operations are frames.

Allocation diagnostics only: timing fields are not used as comparative performance results.

| Case | Concurrent accounted peak Solid → native (KiB) | Post-disposal + GC live Solid → native (KiB) | Allocated bytes/op Solid → native |
| --- | --- | --- | --- |
| fanout/128 | 1082.0 → 1071.8 | 826.0 → 817.9 | 84888 → 92680 |
| chain/128 | 968.4 → 955.0 | 817.1 → 815.6 | 63267 → 62880 |
| diamond/1 | 824.3 → 822.6 | 817.1 → 815.6 | 1817 → 1872 |
| equality/128 | 1081.6 → 1071.5 | 826.0 → 817.8 | 29208 → 37384 |
| unchanged/128 | 1076.3 → 1066.2 | 826.0 → 817.8 | 176 → 176 |
| untracked/128 | 1076.3 → 1066.2 | 826.0 → 817.8 | 176 → 176 |
| inactive/128 | 1076.3 → 1066.2 | 826.0 → 817.8 | 176 → 176 |
| batch/128 | 1081.9 → 1071.7 | 826.0 → 817.8 | 87360 → 95040 |
| branch/128 | 1084.6 → 1073.0 | 830.6 → 819.1 | 57683 → 65632 |
| expensive/128 | 1081.9 → 1071.7 | 826.0 → 817.8 | 84888 → 92680 |
| list/100 | 1417.9 → 1420.5 | 991.6 → 990.3 | 352887 → 352875 |
| list/1000 | 1768.5 → 1759.3 | 1203.3 → 1202.0 | 437377 → 437365 |
| list/5000 | 3882.7 → 3888.3 | 2151.1 → 2149.8 | 858893 → 858881 |
| store/1000 | 5451.7 → 5586.3 | 3538.2 → 3771.1 | 957791 → 958733 |
| select/1000 | 1592.0 → 1594.0 | 1538.1 → 1538.2 | 45083 → 45106 |
| filter/1000 | 2186.7 → 2202.3 | 1549.6 → 1550.5 | 350769 → 351144 |
| partial/1000 | 1591.9 → 1593.8 | 1538.1 → 1538.2 | 33902 → 33899 |
| churn/128 | 1085.6 → 1331.2 | 826.0 → 817.8 | 810203 → 803085 |
| hero-main/1 | 2572.7 → 2571.6 | 2530.3 → 2529.2 | 5634 → 5633 |
| note-main/1 | 3717.5 → 3718.1 | 2286.0 → 2281.3 | 207862 → 209991 |
| note-edit/1 | 3747.5 → 3771.8 | 2358.0 → 2347.2 | 1271606 → 1288271 |

App disposal is unavailable: its collected figure is live mounted application state. Other post-disposal figures include benchmark closures, native UI caches and framebuffer capacity. These are whole-harness values, not graph-only retained bytes.

## Raw data and tail samples

See the corresponding archived `manifest.json` via [the artifact index](ARTIFACTS.md) for each compressed `.jsonl.gz` raw file, command line, input masks and identity hashes. Failed pilot runs are separate artifacts, not exclusions from these paired runs. No unrelated cases are pooled.
