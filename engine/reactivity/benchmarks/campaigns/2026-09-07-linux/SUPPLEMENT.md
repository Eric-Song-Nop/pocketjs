# Supplementary measurements

## Incremental instrumentation calibration

Changes in whole-window CPU with trace timestamps/counters enabled. Common workload callback paths remain in both configurations. Negative values show run noise; these are not costs to subtract.

| Case | Solid | Native |
| --- | --- | --- |
| fanout | -9.05% | +0.93% |
| list | +4.21% | -1.75% |
| untracked | +8.95% | +8.96% |

The 3% pilot target was not met. Primary CPU results use quiet whole-window measurement; traced data is response/component diagnostics. Small traced differences do not establish a migration decision.

## Standalone async host

Wall-clock time to completion of the existing observer body. No network or production UI timing is included. Each variant has 12,000 measured operations per case.

| Case | Median of per-run response p95, Solid → native (µs) |
| --- | --- |
| resource | 48.56 → 39.73 |
| deferred | 139.45 → 116.29 |
| transition | 17.91 → 14.32 |

## Fixed-budget capacity diagnostic

Budget: p95 transaction CPU ≤ 1000 µs and accounted peak ≤ 16777216 bytes. These are example desktop budgets.

- solid: candidate fan-out 16, next tested point 32, confirmation passed: True.
- native: candidate fan-out 64, next tested point 80, confirmation passed: False.

An unconfirmed candidate is not a measured capacity advantage. Search and confirmation samples remain in `capacity/results.json` and the raw records.

## Paced input

All events execute; no coalescing or input dropping. The producer runs outside JS. Each input is assigned a phase against a 60 Hz frame clock. These short runs support p95 exploration; their sample count is insufficient for a published p99.

| Case / rate / burst | Ingress-to-settlement p95 Solid → native (ms) | Ingress-to-UI p95 Solid → native (ms) |
| --- | --- | --- |
| fanout-burst64 | 135.17 → 85.26 | — |
| list-120 | 17.64 → 17.64 | 17.47 → 17.33 |
| list-15 | 15.69 → 15.83 | 15.39 → 15.52 |
| list-30 | 16.37 → 15.76 | 16.00 → 15.33 |
| list-60 | 15.62 → 14.96 | 15.25 → 14.69 |
| list-burst64 | 120.15 → 122.93 | 120.04 → 122.81 |

| Case | Producer lateness p95 Solid → native (µs) | Frame-sampled maximum queue Solid → native |
| --- | --- | --- |
| fanout-burst64 | 191.33 → 190.40 | 64 → 64 |
| list-120 | 180.68 → 180.72 | 2 → 2 |
| list-15 | 194.08 → 191.30 | 1 → 1 |
| list-30 | 200.67 → 189.19 | 1 → 1 |
| list-60 | 186.45 → 186.72 | 1 → 1 |
| list-burst64 | 197.35 → 200.72 | 64 → 64 |

Producer lateness is actual ingress minus planned arrival. Queue depth is sampled at frame admission, not a continuous high-water mark. Entries are medians across runs.

## Ten-minute lifecycle retention

Each variant runs 6,000 root replacements at ten operations/second. Processes run concurrently; CPU/latency are not compared. Samples capture requested live bytes every 100 operations, before diagnostic collection.

| Variant | First / last sample live (KiB) | Maximum sampled live (KiB) | Post-collection live (KiB) | JS / graph after shutdown (bytes) |
| --- | --- | --- | --- | --- |
| solid | 1074.3 / 1074.3 | 1074.3 | 826.0 | 0 / 0 |
| native | 1066.9 / 1299.4 | 1299.4 | 817.8 | 0 / 0 |

Sample endpoints need not match because collection occurs during normal execution. The raw curve and diagnostic collection distinguish bounded accumulation from retained roots. UI framebuffer capacity remains after shutdown and is reported separately.
