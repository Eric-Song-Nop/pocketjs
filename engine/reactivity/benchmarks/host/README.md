# QuickJS native UI benchmark

The harness links the production `engine/quickjs-c/pocket_runtime.c`, pinned QuickJS, the public reactive adapter and the real Rust software UI library. It runs on Linux. It measures CPU work, synchronous transaction response and allocation domains. It does not measure display presentation.

Recorded results: [2026-09-07 Linux campaign](../campaigns/2026-09-07-linux/README.md), with raw archives and reproducible reports.

## Run

From the repository root, install dependencies with `bun install --frozen-lockfile` and `npm ci --ignore-scripts --prefix engine/reactivity`. Supply the QuickJS source directory from the library README. The Rust toolchain is pinned by `engine/ui-cabi/rust-toolchain.toml`.

```sh
QUICKJS_DIR=/tmp/quickjs-2025-09-13 node engine/reactivity/benchmarks/host/build.mjs
node engine/reactivity/benchmarks/host/bundle.mjs
node engine/reactivity/benchmarks/host/apps.mjs
/tmp/pocket-reactivity-host/runner-memory --self-test
BENCH_TRACE=0 node engine/reactivity/benchmarks/host/campaign.mjs /tmp/reactivity-cpu
node engine/reactivity/benchmarks/host/campaign.mjs /tmp/reactivity-timing
BENCH_MEMORY=1 node engine/reactivity/benchmarks/host/campaign.mjs /tmp/reactivity-memory
```

`BENCH_PAIRS` defaults to 20 and `BENCH_COUNT` to 600. Pair order alternates AB/BA, with five seeds. Each case first runs a 40-operation verification pass with framebuffer hashing. The campaign saves compressed raw records, commands, binary/bundle/pack hashes, environment information and per-run summaries. Failed processes save stdout/stderr and fail the campaign. Paths under `/tmp/reactivity-app-{solid,native}` contain generated app artifacts.

```sh
# Fixed arrival schedule, input ingress on a native producer thread, 60 Hz consumption.
BENCH_CASES=list BENCH_MODE=paced BENCH_RATE=120 \
  node engine/reactivity/benchmarks/host/campaign.mjs /tmp/reactivity-paced
# Lifecycle allocation diagnostic; change count/rate for a ten-minute soak.
BENCH_MEMORY=1 BENCH_CASES=churn BENCH_COUNT=1000 \
  node engine/reactivity/benchmarks/host/campaign.mjs /tmp/reactivity-churn
# Stage/timestamp calibration, compared to the same cases with BENCH_TRACE=1.
BENCH_TRACE=0 node engine/reactivity/benchmarks/host/campaign.mjs /tmp/reactivity-calibration
```

The standalone runner accepts bundle, pack, variant, count, size, trace mode, execution mode, seed and offered operations/second. Trace modes are 0 (JS workload markers removed; whole-window CPU only), 1 (timing) and 2 (verification with hashing). Mode `app` executes real application frames; `replay` and `isolated` dispatch a synchronous transaction followed by a frame/tick/render; `paced` dispatches arrived transactions once per 60 Hz frame. Paced queues preserve every offered event up to the preallocated count. There is no event coalescing in these fixtures.

## Interpretation and boundaries

- `runner` uses stock QuickJS and graph allocators; `runner-memory` counts requested bytes in JS, graph and UI domains. Compare time within the timing build and memory within the diagnostic build. Allocation headers and their effect on collection thresholds belong to the diagnostic configuration.
- The desktop benchmark uses a 2 MiB QuickJS stack ceiling for both variants. `BENCH_STACK_BYTES=262144` reproduces the production default. Note boot and a 128-node chain overflowed the default ceiling in preflight. The production default is unchanged.
- App frames use the Hero tape's button masks and a fixed Note down/up scroll sequence. The base Note case is read-only scrolling. `note-edit` installs a deterministic implementation of Note’s svc contract and replays document load, typing, selection, paste, undo/redo and copy. Copy output must match an independent expected string; transport, physical input and filesystem latency are excluded. The viewport is 480×272. App UI timing starts at frame dispatch; it is not an external physical input latency.
- The new list renders twenty bars through the PocketJS Solid universal renderer and real UI tree. It covers swapping, reversing, replacement, 1%/10% updates and viewport movement. The store variant uses `reconcile`. It is a synthetic list application, not the Vue Clear application. Separate `select`, `filter` and `partial` fixtures hold the viewport fixed and measure keyed selection, filtering and one visible signal update.
- Graph callbacks and list data have an independent final-value model. Verification compares final computation state, native property write counts and all-frame framebuffer hashes. Assertions and hashes run in the verification pass; the timed pass retains a final oracle check outside the measurement window.
- Native UI hooks count property, property-batch and text operations at their C return boundary. A batch counts as one host call. Graph memo/observer markers wrap existing workload consumers. Graph settlement is synchronous dispatcher return; no asynchronous cause propagation is claimed. App settlement is frame-call return, including jobs and ticks.
- Raw outcome codes are 0 completed, 1 unchanged, 2 filtered. Other outcomes fail the process and retain failure artifacts. These fixtures do not generate merged or cancelled input. Missing completion is a campaign failure. Latency samples for filtered/unchanged operations do not enter completed-transaction percentiles.
- `cpu_ns` on transactions covers dispatcher or app frame work. Summary CPU includes frame/tick/render and driver work. Stage CPU is diagnostic; idle includes host work and must not be added to summary CPU. CPU excludes sleep. Wall-clock response includes waiting. Raw nanosecond counters are decimal strings.
- Memory totals sum concurrent requested bytes across domains. Whole-process `ru_maxrss` is a process-lifetime high-water mark, not an active-window peak. Bundle/pack storage, trace buffers, allocator metadata and C stacks are outside the three allocation domains and remain represented in RSS. A zero-valued unavailable domain in the timing build has `available:false` and must not be treated as a memory measurement.
- Disposal is available for graph/list fixtures. App disposal is marked unavailable. Forced collection follows the timed window. UI shutdown retains framebuffer vector capacity; the diagnostic reports it. JS and graph allocations must reach zero after runtime shutdown.

The complete [design](../DESIGN.md) remains the target for async provenance, cancellation, production coalescing, editing-capable hosts, device campaigns and presentation evidence. Unsupported capabilities are explicit in each manifest. This implementation does not establish those results by inference.

## Load and retention diagnostics

`BENCH_SIZE` selects a size within the case matrix. `BENCH_BURST` groups 1–1,024 arrivals at the same planned time while preserving the declared mean arrival rate. Seeds shift the input phase against the fixed frame clock. Every admitted operation still executes; this measures backlog without a coalescing policy. Memory builds record live domain bytes every 100 operations in preallocated retention records, then serialize them after timing.

`node engine/reactivity/benchmarks/host/capacity.mjs /tmp/reactivity-capacity` searches fan-out under a declared p95 CPU budget (default 1,000 µs) and accounted memory ceiling (default 16 MiB). It records the search and 20 confirmation runs per candidate/next point. A candidate that fails confirmation is reported as unconfirmed; the diagnostic does not claim an exact maximum from a noisy boundary. These are example desktop budgets, not device adoption criteria.

`node engine/reactivity/benchmarks/host/async.mjs /tmp/reactivity-async` measures resource completion/error/stale-response rejection, deferred updates and transitions in the standalone QuickJS test host. It records existing-observer completion time, asserts expected values and compares observation counts. No network or production UI host support is implied.

`node engine/reactivity/benchmarks/host/soak.mjs /tmp/reactivity-soak` runs 6,000 root replacements over ten minutes per variant. It launches two processes for retention diagnostics; their CPU and latency fields are not comparative performance results.

The initial timing campaign at commit `97f8608` records list UI completion at the end of the JS property wrapper; that includes mirror bookkeeping after the native call. Subsequent load campaigns keep the native setter-return timestamp and do not overwrite it with the JS marker. CPU work and final state are unchanged by this boundary clarification. Memo/observer markers identify completion of the callback body; transaction settlement includes the callback return and the rest of synchronous propagation.

The initial calibration found about 9% incremental timing overhead in the untracked-read control and noise above the 3% target in other short comparisons. CPU publication therefore uses `BENCH_TRACE=0`: marker calls are removed from graph/list fixture source and stage/per-operation clock reads are disabled. The measured CPU window still includes the real frame/tick/render and driver work. Detailed `BENCH_TRACE=1` runs provide component/response diagnostics; differences of a few percent in those diagnostics do not establish an adoption decision.

After extracting the published archives, `python3 engine/reactivity/benchmarks/host/verify-results.py <campaign-directory> ...` audits raw records, causal timestamp order, paired outcomes and instrumented runtime shutdown. `report.py` regenerates per-campaign tables; `supplement.py <extracted-root>` regenerates the supplemental report. `plot.py <cpu-directory> <memory-directory> <output-stem>` creates SVG and PNG figures using matplotlib.

`retention-plot.py <soak-directory> <output-stem>` generates the retention figure and domain-byte CSV from the sampled raw curve. Lines connect samples and do not establish peaks between samples.
