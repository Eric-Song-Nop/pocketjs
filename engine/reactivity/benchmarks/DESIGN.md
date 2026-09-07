# Reactive cost, memory and response benchmark

Status: **Linux host implementation and measurements are available** in the [2026-09-07 campaign](campaigns/2026-09-07-linux/README.md). This specification also defines device, display, cancellation, coalescing and async provenance work beyond that campaign. The [public adapter results](PUBLIC-RESULTS.md) remain separate microbenchmarks.

## Questions and comparison

The experiment answers three questions: how much CPU and allocation work an identical update requires; how long a change takes to reach its intended consumers; and how much live memory the application retains. **FPS is context, not the primary score.** A fixed refresh rate can hide both CPU savings and changes in response time.

The primary comparison is pinned production Solid 1.9.13 versus the complete public adapter in `../solid/`, in the same QuickJS build and PocketJS native UI host. Keep application source, renderer, assets, compiler settings, input, viewport and runtime configuration equal. Record source, bundle and executable hashes. Resolve application imports, store imports and the universal renderer to one reactive runtime per variant. A second Solid instance invalidates the comparison.

The small JS graph and numeric native prototype remain diagnostic comparisons. Label their restricted semantics. Their 21–28× audit result cannot be substituted for the complete adapter's result. Native UI property bindings, if implemented later, form a third named variant with the same observable behavior; report their avoided JS work as a separate architectural change.

## Execution modes

| Mode | Input and clock | Purpose |
| --- | --- | --- |
| Deterministic replay | Fixed logical frame index, delta and input assignment; execute without wall-clock pacing | Compare equal work, CPU, allocation, state and rendering |
| Isolated transaction | One operation after the previous measured operation settles | Measure propagation service time without an input queue |
| Paced open-loop replay | Input arrivals fixed before execution, independent of completion; production frame pacing | Measure waiting, response tails, coalescing and overload |
| Capacity sweep | Increase a declared workload dimension under a fixed CPU, latency and memory budget | Find supported load; preserve the budget and quality policy |
| Lifecycle soak | Repeat mount, interaction, replacement and disposal | Measure retained memory, collection effects and latency drift |

Use deterministic replay to establish equal work before timing the application. In open-loop replay, different completion speeds can change which events share a frame or batch. Require equal offered input and the same production coalescing policy, then report delivered work and coalescing. Do not claim equal executed work if they differ.

Use an input producer outside the blocked JS execution path. Preserve planned arrival and actual native ingress timestamps. A producer delayed by the OS must not fabricate an earlier ingress. Report producer lateness separately. A bounded queue must record overflow and its declared drop policy. Never slow the producer to let the slower variant catch up. Closed-loop throughput is not an open-loop response-time measurement.

## Causal timing contract

Use one native monotonic clock for all wall-clock timestamps. Store nanoseconds as decimal strings in JSON to avoid JS integer precision loss. Record clock resolution and measured read overhead. Keep logical UI time separate. Record thread CPU time where available; unsupported counters are null with a reason, never zero.

Each input has `operation_id`; each batch has `transaction_id`; each changed source has a monotonically increasing revision. Targets use stable application names plus mount generation, not addresses. One transaction can contain multiple operations and multiple sources. Trace records carry the actual causal operation set or a reference to a stored set. A global “last input” variable cannot attribute overlapping jobs or resources.

| Marker | Exact boundary |
| --- | --- |
| `planned` | Scheduled external arrival offset from run start |
| `ingress` | Native input producer accepts the event |
| `dispatch` | Host starts handling that input |
| `write_begin`, `write_end` | Entry and return of the existing setter call |
| `batch_release` | Outer batch callback has finished; pending propagation may still be running |
| `memo_done` | Existing selected memo callback returns its value |
| `observer_done` | Existing selected observer callback returns |
| `ui_write_done` | Existing native UI property setter returns for the target revision |
| `settled` | All required sinks for the transaction have reached the expected final revision, or a declared terminal outcome applies |
| `render_done` | Raster/render call returns for a frame containing the target revision |
| `presented` | Host confirms presentation of that frame, only when the platform exposes that evidence |

Wrap existing computations and setters; do not add a tracking observer or read signals to obtain instrumentation data. Preserve return values, exceptions, owner and listener context. Carry causal tokens through supported host jobs. Attribute resource settlement to its request generation and injected response, including stale responses.

`batch_release` requires a hook at callback exit inside the outer batch, not a timestamp after `batch()` returns. A memo read inside a batch can execute before that marker. Do not assume all markers form one strictly ordered sequence. `memo_done` records callback completion; equality suppression is a separate outcome, since the computed value may not propagate.

Required derived latencies:

- Producer lateness: ingress minus planned arrival.
- Admission delay: dispatch minus ingress.
- Setter duration: write end minus write begin, including synchronous propagation performed by the setter.
- Target propagation: target completion minus causally relevant write begin.
- Transaction completion: settled minus first write begin; also report settled minus ingress for each included input.
- Batch flush tail: settled minus batch release, when settlement occurs after release. Report pre-release completion as its own category.
- UI response: UI write done minus ingress; presentation response is separate and only available with a presentation marker.

These intervals overlap and must not be added to estimate CPU work. Native UI property completion is not proof that pixels appeared on a display. Framebuffer return is not presentation.

Define required sinks and expected revisions from the scenario's independent state oracle. Settlement is bounded to affected work, not global event-loop idleness: animation and timers may never become idle. Sinks that settle in later jobs retain their causal token. An operation completes only when all required sinks complete or a specified terminal status is reached.

Every operation receives exactly one terminal status: `completed`, `unchanged`, `filtered`, `coalesced`, `cancelled`, `error` or `timeout`. `unchanged` means the source comparator rejected the write; `filtered` means accepted work had no expected downstream change, including an inactive branch or unchanged memo output. Record which case occurred. `coalesced` names its superseding operation or batch; do not assign it zero latency or invent an observer callback. Keep first-input waiting time and last-write propagation time for the surviving batch. Missing required callbacks are errors, not filtered updates.

Report every status count with the offered-input denominator. Completed latency distributions exclude other statuses; publish their counts and timeout lower bounds alongside them. **A faster percentile obtained by dropping slow updates is not a performance improvement.**

## Compute and allocation accounting

Report CPU microseconds per accepted operation, per completed transaction and per active frame, as well as total CPU for the fixed replay. Include absolute values, p50/p95/p99 service distributions and native/Solid ratios. Separate initialization, warm-up, active updates, idle frames and teardown.

The native host should bracket input dispatch, JS execution including synchronous native calls, Promise-job drain, UI tick/layout, rendering and host overhead. Use non-overlapping CPU spans for totals; nested detail spans are diagnostic. A “JS stage” includes C calls made by JS and must not be described as pure interpreter time. Report process CPU separately if renderer threads contribute. Wall time excludes neither preemption nor waiting; CPU time does. Do not estimate sub-frame CPU using periodic process `%CPU` samples.

Count accepted writes, tracked/untracked reads, computation executions, equality suppressions, edge additions/removals, native binding calls, JS callbacks from native code and UI writes in a diagnostic run. Count computation kinds separately. Correctness traces must show that the deterministic variants perform the same required semantic work. Graph implementation counters may differ by design.

Memory accounting has three views:

| View | Required output |
| --- | --- |
| Allocation domains | JS allocator, native graph/bindings, UI/renderer/assets, other host allocations |
| Whole process | RSS baseline/peak/end and platform availability; allocator totals do not equal RSS |
| Lifecycle | After boot, after mount, active peak, after disposal, after equal idle time, and diagnostic post-collection |

For each instrumentable domain record live requested bytes, peak live requested bytes, allocation count, cumulative allocated bytes and frees. Define realloc accounting as a successful new-size allocation event with replacement of the old live size; record failures separately. This measures allocator requests, not physical bytes copied. Report usable capacity only when the allocator supports it and label it separately. Charge each allocation to one owner domain. JS objects that represent graph nodes remain in the JS domain; their C edges remain in the native domain.

Compute total accounted peak from concurrent domain totals, **not the sum of peaks reached at different times**. Use allocator events or a shared aggregate counter for this peak. Sampled RSS is a sampled peak and must include its sampling interval. Report instrumentation buffers separately while retaining them in whole-process RSS. Report requested bytes per live node/edge only with node and edge counts; do not infer these costs from RSS differences alone.

Use identical normal collection policy in timed runs. QuickJS reference-count work is distributed through execution; a cycle-collection pause counter does not capture all reclamation cost. If cycle-collection hooks require patching QuickJS, apply the identical patch to both variants and record its hash. Forced collection belongs to a separate retention diagnostic after disposal, not between timed updates. Native graph allocation needs its own hooks; a QuickJS heap limit does not limit external C allocations.

For the soak, record retained bytes against completed lifecycle count and compare repeated plateaus. Track live owners/nodes/edges and pending jobs to distinguish caches from leaked roots. A rising RSS curve alone does not prove a leak. Run sanitizers as correctness checks outside performance measurements.

## Scenario matrix

All data generators have versioned seeds; store generated fixture hashes and exact sizes in the campaign manifest. Input preparation outside the timed region must be the same for both variants. Application parsing, formatting and object creation caused by an input stay inside the measured work.

| ID | Workload and size sweep | Main observations |
| --- | --- | --- |
| G1 | Untracked reads; equal writes; inactive branch writes | Boundary overhead and no-work controls |
| G2 | Fan-out 1, 16, 128, 1,024 sinks; chain depth 1, 16, 128, 512 | Cost per affected computation; width/depth response |
| G3 | Diamonds and shared memos; change versus unchanged derived result | Glitch-free final state, computation counts, equality filtering |
| G4 | Branch switching with 2/16/128 dependencies; batches of 1/8/64 writes | Detach/attach allocation, first-input and flush response |
| G5 | Same graph with cheap arithmetic and fixed expensive JS callbacks | Dependency-management share of total compute |
| A1 | Hero recorded interaction, animation and idle frames | Existing small-app and render-dominated control |
| A2 | Note read-only scroll and document replacement; editing/selection/undo on a capable host | Actual business JS, visible content and input response |
| A3 | New Solid list: 100/1,000/5,000 records, fixed viewport and visible count | Insert, remove, replace, select, swap, 1%/10% updates, reorder and filtering |
| L1 | Repeated root/list mount, branch churn and dispose; 1,000 cycles plus a 10-minute paced soak | Retention, cleanup cost, response drift |
| H1 | Resource success/error/stale result, deferred work and transition fixtures on a supported host | Job scheduling, cancellation and settlement response |

The G workloads run with real JS callbacks and complete public semantics. Existing numeric cases may be reported in an appendix. Keep graph depth below the adapter's current 1,024 traversal guard; add a separate boundary correctness test rather than treat thrown errors as throughput.

A3 must be a Solid application. The existing Clear list uses Vue and cannot serve as the Solid baseline. Import reactive primitives and control flow from `solid-js`, and PocketJS host/runtime APIs from `@pocketjs/framework/*`. Add paired plain signal and store/reconcile cases with the same final list state; compare variants within each case, not unlike application strategies as one runtime ratio.

For Note, read-only and editing cases are separate capabilities. Headless/device hosts without the desktop input service must not claim to benchmark editing. Pin document bytes, font assets, viewport, overscan, selection positions and edit payloads. Disable external I/O or replace it with deterministic local fixtures in both variants; report the exclusion. For Vapor, incremental input uses `RelativeAxis`/`onAxisDelta`, never device SDK events or fake buttons.

For each interactive case run isolated changes, a steady open-loop stream and bursts. Initial load points are 0.25, 0.5, 1 and 2 offered operations per logical frame; bursts contain 8 and 64 operations. These are seed configurations, not a universal input model. Preserve scenario-specific units and measured application traces. Sweep arrival phase across the frame period using a fixed seed, and include immediately-before/after input-sampling boundaries. Record the host's actual input-sampling policy.

Fix logical frame delta and native tick count in deterministic mode. Pin the target host's normal cadence in paced mode and record deadlines missed, input queue depth and oldest pending input age. Do not skip rendering or logical updates to make one variant meet its budget. If production drops/coalesces work, keep that policy equal and report it.

H1 initially belongs to the standalone host suite. The production compiler currently rejects resource/transition APIs, and the test runner's timer/MessageChannel support is not production host support. Benchmark production async UI only after implementing and validating that host contract. Network latency is replaced with declared response arrivals; runtime delay starts from response ingress.

## Correctness gates

Before measuring, run the existing differential public API, store, host and lifetime tests. Then replay each scenario against both variants and an independent model of final state and required sinks. Compare transaction traces, memo/observer counts, UI property values, mount/disposal counts and framebuffer hashes at declared checkpoints. Exact framebuffer equality requires identical assets and the same renderer/backend. Across platforms, validate on each platform rather than require cross-platform raster identity.

Keep all correctness assertions and framebuffer hashing out of the timed pass. Run the identical seed/input again with verification enabled. The timed pass retains lightweight operation counts and final checksums, calculated outside the measured update where possible. Detailed instrumentation gets its own pass. Seeded fixtures must include no-op writes, branch switches, memo filtering, disposal during propagation, overlapping async requests and stale results where supported.

Fail publication for state divergence, missing completion, unhandled errors, trace overflow, unreported drops or variant identity mismatch. A timeout is retained in raw results and fails a normal-load case; an intentional overload case reports it as an outcome, never a successful capacity point.

## Measurement overhead

Use a preallocated native binary trace buffer and serialize after the measurement window. No console output, file I/O, heap allocation for trace records or frame hashing inside that window. Record buffer size and overflow count. Sampling uses the same preselected operation IDs for both variants and retains all status counters; do not sample only fast completions.

Run three configurations: counters disabled, minimum timing, and detailed tracing/allocation diagnostics. Measure overhead on both runtimes and an empty hook control. The pilot target for minimum timing is at most 3% change in total fixed-work CPU; this is an instrumentation acceptance target, not an assumed fact. If exceeded, reduce sampling or use batch timing, repeat the pilot, and freeze the choice before the campaign. Do not subtract an estimated hook cost from every observation. Report latency below clock/measurement resolution as unresolved instead of producing a large speedup ratio.

## Campaign and statistical protocol

A campaign manifest freezes the comparison commits, dependency and toolchain versions, build flags, CPU/OS/device, power/governor policy, affinity, viewport, frame cadence, heap settings, seeds, arrival schedule, queue/coalescing policy, warm-up, run length, sampling, timeouts and budgets. Store environmental changes and interruptions. Use release builds without sanitizers or profilers for primary timing. Emulator, desktop and physical device results are separate populations.

1. Build both variants from the same base/toolchain and verify bundle runtime identity. Record executable and fixture hashes.
2. Run correctness and instrumentation pilots. Determine adequate operation count and freeze the campaign plan before collecting reportable runs.
3. Use 20 independent paired process runs per primary case, balanced AB/BA order, with five fixed seeds repeated four times. Warm-up uses a fixed declared amount of work, not an adaptive stop chosen per runtime. Measure boot in separate fresh-process runs.
4. Collect at least 10,000 completed sampled target transactions per variant per case before publishing a p99. Increase the planned duration based on the pilot; otherwise label the tail estimate insufficient. Counts alone do not remove correlation, and no synthetic repeated events may inflate this count.
5. Compute per-run summaries and paired native/Solid ratios. Report median absolute cost and the paired effect with a 95% bootstrap confidence interval resampling run pairs, stratified by seed. Use a fixed bootstrap seed and 10,000 resamples. Do not treat frames from one process as independent experiments.
6. Publish every run, terminal count and exclusion reason. Predeclare exclusions such as external interruption or corrupt traces; retain excluded artifacts. Do not remove slow runs because of GC or scheduling. Do not pool graph sizes, applications, machines or load levels into one latency distribution.

Report CPU and memory ratios as native/Solid, lower is better. If also reporting speedup, label it Solid/native. For a zero denominator report null, not infinity. Show absolute microseconds and bytes beside percentages. Separate statistical uncertainty from clock limits and instrumentation overhead.

For capacity, declare a latency percentile/deadline, CPU allowance, total memory ceiling, timeout/drop limit and required output quality before the sweep. Increase one dimension geometrically, bracket failure, then search within that bracket. Revalidate the winning point and its next failing point with the paired protocol. A QuickJS-only heap cap cannot represent a total memory budget. There is no default migration threshold: publish compute/latency/memory tradeoffs, then apply the project's declared device budget.

## Artifacts and record contract

Each campaign directory contains `manifest.json`, immutable fixture files or their resolvable hashes, raw per-run `events.jsonl` and `metrics.json`, correctness traces, build logs, and a generated report. Archive the exact command lines and environment settings needed to repeat it. A report links its input manifest and raw files. Failed runs remain present.

The following are protocol examples, not existing CLI output or measured data:

```json
{
  "schema_version": 1,
  "record_kind": "event",
  "run_id": "example-solid-seed1-pair1",
  "operation_id": "input-42",
  "transaction_id": "batch-9",
  "target_id": "list:mount2:selected-label",
  "source_revisions": {"selected": 17},
  "causes": ["input-41", "input-42"],
  "marker": "ui_write_done",
  "wall_ns": "123456789012345",
  "thread_cpu_ns": null
}
```

Every record requires schema version, record kind and run ID. Events require marker and wall timestamp; operation/transaction/target IDs and revisions are required when applicable. Missing CPU support is recorded in manifest capabilities. A terminal event additionally requires `status`, `reason`, required/completed target IDs and, for coalescing, `superseded_by`. Run-level events omit inapplicable IDs. IDs are unique within a run; cross-run comparisons use scenario semantic IDs. Consumers reject unknown schema versions, duplicate terminal outcomes and incomplete cause references.

`metrics.json` requires variant identity, scenario and seed, offered/admitted/accepted/completed counts, every terminal status count, trace overflow/drop counts, timing distributions with sample counts, per-domain memory and allocation totals, whole-process memory, CPU totals by non-overlapping stage, baseline/warm-up/measurement boundaries and final correctness checksum. Each metric specifies unit, aggregation, measurement mode and availability. Raw latency samples stay available for recomputation. All integers beyond JS's exact range use decimal strings.

The report's primary table has one row per scenario/size/load: Solid and native CPU per transaction; propagation p50/p95/p99; ingress-to-UI p95/p99; accounted peak/retained bytes; allocation bytes per accepted write; and completion/coalescing/timeout counts. Include confidence intervals and absolute differences. Plots show latency versus offered load, memory versus lifecycle count, and CPU versus affected computations. Frame rate and deadline misses provide context alongside these metrics.

## Implementation sequence and acceptance

| Stage | Change | Acceptance evidence |
| --- | --- | --- |
| 1 | Production QuickJS host benchmark entry point and compiler backend selection | Both variants use the same native UI backend; one reactive runtime per bundle; synchronous app replay agrees |
| 2 | Monotonic/CPU timing, operation provenance and completion protocol | Hand-computable chains, batches, filtering and delayed jobs produce correct intervals and terminal counts; overflow/timeout detection works |
| 3 | Allocation domains and instrumentation calibration | Known allocate/reallocate/free fixtures reconcile totals; domain peaks aggregate at one instant; overhead pilot meets frozen policy |
| 4 | Versioned graph, Hero, Note and Solid list fixtures; deterministic and open-loop drivers | Independent state oracle, UI checkpoints and offered-input replay pass; host capabilities gate unsupported cases |
| 5 | Report generator, paired runner and device campaigns | Raw artifacts reproduce tables; all correctness gates pass; desktop/device/emulator results stay separate |

Implement these as successive draft PRs on the fork, based on the preceding stack branch. This design PR does not claim those stages exist.

Existing integration points: [`pocket_runtime.h`](../../quickjs-c/pocket_runtime.h) exposes optional stage/harness hooks; [`pocket_runtime.c`](../../quickjs-c/pocket_runtime.c) brackets JS/jobs/ticks and exposes rendering. Harness calls do not drain jobs, so the driver must apply the actual host turn policy. [`jsx-plugin.ts`](../../../framework/compiler/jsx-plugin.ts) pins Solid resolution and rejects unsupported async imports; backend selection must cover renderer/store resolution and build cache identity. [`tools/tape.ts`](../../../tools/tape.ts) provides replay/hash conventions but runs Bun plus Wasm UI, so its elapsed time is not QuickJS performance. [`tools/bench-desktop.ts`](../../../tools/bench-desktop.ts) provides input/ready conventions, not the required sub-frame timing method.

QuickJS supports custom allocation through `JS_NewRuntime2`; its memory limits cover the runtime rather than unrelated native allocations ([QuickJS memory handling](https://bellard.org/quickjs/quickjs.html#Memory-handling)). Pin implementation details to the experiment's QuickJS version when adding hooks. Open-loop arrival recording is intended to avoid hiding waiting time by issuing fewer requests during stalls; histogram correction is not a substitute for recording actual offered input and outcome counts.
