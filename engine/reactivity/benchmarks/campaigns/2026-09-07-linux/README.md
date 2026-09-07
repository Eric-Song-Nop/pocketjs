# QuickJS native reactivity host results — 2026-09-07

**The complete adapter reduces CPU work in dependency-heavy graphs, but does not reproduce the numeric prototype's 21–28× advantage.** Fan-out CPU falls from 1.82 ms to 1.05 ms per update, about 1.7× faster. List, store and application results range from small improvements to small regressions. These measurements support further targeted work; they do not support replacing the runtime across PocketJS on performance grounds alone.

The comparison uses Solid **1.9.13** and the complete public adapter: C dependency tracking/traversal with Solid's attributed JS ownership, scheduling and public API semantics. Both execute JS application callbacks and use the same native renderer. This is not a comparison against the restricted numeric prototype, and no direct native state-to-UI binding is enabled.

## CPU per equal unit of work

Primary results use a quiet build: no per-operation/stage clock reads and no JS workload marker calls. Whole-window thread CPU includes dispatch, the native frame/tick/render path and driver work, divided by accepted operations. An application operation is one replayed frame. **No FPS score is used.**

| Case | Solid → native CPU/op | Paired native / Solid [95% CI] |
| --- | --- | --- |
| Fan-out, 128 memos and 128 observers | 1.820 → 1.054 ms | 0.58 [0.58, 0.59] |
| Dynamic branch, 128 | 1.633 → 0.853 ms | 0.53 [0.48, 0.59] |
| Expensive JS callbacks, 128 | 7.191 → 6.394 ms | 0.89 [0.87, 0.91] |
| Mixed list operations, 1,000 records | 1.475 → 1.535 ms | 1.03 [1.01, 1.06] |
| Store/reconcile, 1,000 records | 9.062 → 9.426 ms | 1.03 [1.02, 1.05] |
| Single visible row update, 1,000 records | 88.40 → 84.55 µs | 0.99 [0.95, 1.05] |
| Filter, 1,000 records | 1.059 → 1.055 ms | 0.99 [0.97, 1.01] |
| Hero frame replay | 130.58 → 126.06 µs | 0.96 [0.93, 1.00] |
| Note scroll frame replay | 1.109 → 1.170 ms | 1.03 [1.00, 1.06] |
| Note editing service replay | 8.008 → 7.724 ms | 0.95 [0.93, 0.98] |

Values are medians across runs. Ratios are medians of paired ratios, so a ratio need not equal the quotient of the two displayed medians. Confidence intervals resample process pairs within five seed strata, with 10,000 bootstrap draws. Each configuration has 20 process pairs, 100 warm-up operations and 600 measured operations per process. The 21 configurations supply 504,000 measured operations plus separate verification runs. App replays use fixed tapes across seed labels; those labels do not represent five distinct app histories. Seeded graph/list inputs vary by seed, and paced runs also vary arrival phase. Intervals describe variation in these runs on this host, not portability to another device or a correction for multiple comparisons. A few-percent change remains a small effect even when its interval excludes 1.

[All CPU cases](CPU.md) · [Machine-readable effects](cpu-effects.json)

## Time from change to response

A native producer records input ingress outside JS. A consumer admits queued updates against a 60 Hz frame clock. Every offered update executes; there is no coalescing or dropping. Response includes queue wait plus synchronous propagation. UI response ends when the corresponding native property/text call returns; it does not end at display presentation.

| Workload | Median of per-run ingress-to-settlement p95, Solid → native |
| --- | --- |
| List, 1,000 records, 15 updates/s | 15.69 → 15.83 ms |
| List, 1,000 records, 120 updates/s | 17.64 → 17.64 ms |
| List, 64-update bursts, mean 120/s | 120.15 → 122.93 ms |
| Fan-out 128, 64-update bursts, mean 120/s | 135.17 → 85.26 ms |

**A fixed frame rate can hide saved CPU work; a burst exposes its effect on queue delay.** Fan-out burst response improves about 37% in this campaign. The list does not show the same benefit. These are p95 diagnostics, with 1,200 or 2,560 samples per variant/case; that is insufficient for a published p99 estimate. We do not infer a universal latency improvement from them.

Standalone QuickJS async tests also exercise resources, deferred updates and transitions. Their observer-completion p95 values are in [the supplement](SUPPLEMENT.md). They use the test host, without network or production UI async provenance. Note editing has quiet CPU and correctness results; no dedicated traced editing response campaign is published.

## Memory and lifecycle

See [the allocation report](MEMORY.md) and [ten-minute retention results](SUPPLEMENT.md). Memory runs use a separate allocator-instrumented executable. No CPU or response comparison uses those runs; the memory campaign and retention processes ran concurrently.

| Case | Accounted peak Solid → native | Allocated bytes/op Solid → native |
| --- | --- | --- |
| Fan-out 128 | 1,082.0 → 1,071.8 KiB | 84,888 → 92,680 |
| List 1,000 | 1,768.5 → 1,759.3 KiB | 437,377 → 437,365 |
| Store 1,000 | 5,451.7 → 5,586.3 KiB | 957,791 → 958,733 |
| Root replacement 128 | 1,085.6 → 1,331.2 KiB | 810,203 → 803,085 |
| Note editing | 3,747.5 → 3,771.8 KiB | 1,271,606 → 1,288,271 |

**Lower CPU does not imply fewer allocations.** Fan-out allocates about 9.2% more bytes per operation with the native adapter, while its concurrent peak falls about 0.9%. Root replacement allocates fewer bytes in total but reaches a higher peak. Both allocation traffic and retained memory are needed to describe this tradeoff.

The reported peak sums **concurrent requested live bytes** in QuickJS, the native graph and Rust UI. It is not the sum of independent domain peaks. Allocated bytes/op count allocations during the measured window, including short-lived work. RSS is a process-lifetime high-water mark in the raw summary, not an active-window peak. C stacks, bundle/pack buffers, trace buffers, allocator headers and fragmentation are outside the three domains. The allocator headers can affect QuickJS collection thresholds, so this is the instrumented configuration's memory behavior.

Graph/list disposal stops reactive computations. The rendered native tree remains allocated in these fixtures. App disposal is unavailable: app post-collection figures describe a mounted app. Post-disposal totals therefore must not be called graph-only retained bytes. UI shutdown retains 522,240 bytes of framebuffer capacity; JS and graph domains must reach zero.

During the ten-minute churn run, Solid samples stay at 1,074.3 KiB. Native samples alternate between 1,066.9 and 1,299.4 KiB, returning to the lower plateau through the run. **Native has higher transient retention in this workload.** After disposal and diagnostic collection, totals are 826.0 → 817.8 KiB; both JS and graph domains reach zero at shutdown. This is evidence of repeated plateaus over 6,000 replacements, not a proof of leak freedom for other workloads.

![CPU and accounted peak memory ratios](ratios.png)

[Retention curve](retention.png) · [Sampled domain bytes](retention.csv)

## Validation, environment and limits

- Both variants pass 40-step preflight per case. Graph/list steps have an independent value oracle; final state/computation counts, native UI call counts and framebuffer hashes must match. Measured pairs check final state, counts and writes. Note editing also asserts the exact copied text after selection, typing and undo/redo. Assertions and pixel hashing run outside comparative timing.
- The host is Linux x86-64, Intel i7-8665U, eight logical CPUs, `powersave` governor, with no CPU affinity pinning. Timing campaigns ran in sequence. Desktop background activity and thermal/frequency variation remain limitations. [Environment](environment.json) records tool versions and binary hashes.
- QuickJS is the 2025-09-13 release `-2`; both variants have a **2 MiB stack ceiling**, a 480×272 viewport and the same assets. Solid Note boot and chain-128 overflowed the production 256 KiB ceiling in pilots. The production default was not changed. This campaign does not establish operation within a small device's stack or memory budget.
- The C host is the production PocketJS runtime linked to the real Rust software UI library. Hero and Note use real app bundles. Note editing replays the service protocol; physical keys, transport and filesystem latency are excluded. Native property completion is not physical display latency.
- The first traced campaign's list UI timestamp includes JS mirror bookkeeping after the native setter. Later load/interaction runs retain the C setter-return timestamp. The original records remain published in [the timing diagnostic](TIMING-DIAGNOSTIC.md); [interaction timing](INTERACTION-TIMING.md) uses the later boundary. The two boundaries are not pooled.
- Incremental instrumentation calibration exceeded the 3% target: the untracked control showed about 9%. CPU conclusions therefore use the separate quiet campaign. The original detailed timing campaign remains diagnostic evidence; its small deltas are not used to decide migration.
- The fixed-budget capacity search did not confirm the native candidate in its repeat runs. No capacity multiplier is claimed. Failed pilots, calibration runs and search/confirmation samples are retained; no failed formal paired run was dropped.

The [design](../../DESIGN.md) covers further size sweeps, device, display, cancellation, coalescing and async provenance work. This campaign does not attribute GC pause time or prove bounds on live owner/edge counts. Those capabilities are not established by this report. Public API compatibility is addressed by the separate [compatibility inventory](../../../solid/API.md), not inferred from benchmark coverage.

## Reproduce and inspect

Follow the [host setup](../../host/README.md). Run CPU, traced response and memory campaigns as separate configurations. Do not run comparative timing alongside other benchmark processes.

```sh
BENCH_TRACE=0 node engine/reactivity/benchmarks/host/campaign.mjs /tmp/cpu
node engine/reactivity/benchmarks/host/campaign.mjs /tmp/timing
BENCH_MEMORY=1 node engine/reactivity/benchmarks/host/campaign.mjs /tmp/memory
BENCH_CASES=list BENCH_SIZE=1000 BENCH_MODE=paced BENCH_RATE=120 BENCH_COUNT=60 \
  node engine/reactivity/benchmarks/host/campaign.mjs /tmp/load-list-120
BENCH_CASES=fanout BENCH_SIZE=128 BENCH_MODE=paced BENCH_RATE=120 BENCH_BURST=64 BENCH_COUNT=128 \
  node engine/reactivity/benchmarks/host/campaign.mjs /tmp/load-fanout-burst64
node engine/reactivity/benchmarks/host/async.mjs /tmp/async
node engine/reactivity/benchmarks/host/capacity.mjs /tmp/capacity
node engine/reactivity/benchmarks/host/soak.mjs /tmp/soak
python3 engine/reactivity/benchmarks/host/report.py /tmp/cpu /tmp/timing /tmp/memory
```

[Artifact index](ARTIFACTS.md) lists the archives and checksums. Extract all archives into the same empty directory to preserve manifest-relative paths. The CPU report combines three campaigns; each source manifest retains its own commit/diff snapshot and binary hash. The original 17-case quiet campaign used the layer-7 runner, while editing and interaction campaigns used the layer-8 implementation. Common original fixture bundles remained byte-identical. Current source reproduces the methodology; historical artifacts preserve the exact recorded inputs and provenance.
