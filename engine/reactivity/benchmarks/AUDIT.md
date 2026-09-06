# Independent timing and build audit

**The large ratios reproduce for the numeric/boolean prototype's dependency-heavy microbenchmarks.** They do not establish performance for a future complete public API implementation.

The audit times all 2,000 updates in one interval, with no per-update clock calls, timing array or percentile calculation. A parent Node process also records process wall time. Three repetitions per workload and variant match computation counts, observer counts and checksums. The expensive JS workload remains close to parity.

| Workload | Original build Solid/native | Upstream Makefile build Solid/native |
| --- | ---: | ---: |
| Fanout | 22.68× | 22.18× |
| Equality suppression | 22.48× | 21.46× |
| Chain | 29.63× | 28.02× |
| Branch switching | 23.93× | 20.99× |
| Expensive JS | 1.02× | 1.04× |

Ratios divide the median of three batch mean latencies. [Original-build observations](audit-original.jsonl) and [upstream-build observations](audit-upstream.jsonl) include internal batch time, external wall time and complete counters. External wall time includes startup, compilation, warmup and teardown, so it is a consistency check rather than the same latency measure.

The audit found that the original CMake build omitted **`-fwrapv`, required by QuickJS's upstream Makefile for signed overflow**. CMake now includes it. The independent build uses the archive's own Makefile (`-O2 -fwrapv`, assertions enabled), linking the same runner and native library against its `libquickjs.a`. It still reproduces the large ratios. Original reports remain historical observations of the earlier build, not results for the corrected build.

From `engine/reactivity/`, reproduce the independent build and audit:

```sh
make -C /tmp/quickjs-2025-09-13 -j4 libquickjs.a
cc -O2 -fwrapv -I/tmp/quickjs-2025-09-13 -Icore \
  core/reactivity.c bindings/quickjs/runner.c \
  /tmp/quickjs-2025-09-13/libquickjs.a -lm -lpthread -ldl \
  -o /tmp/pocket-reactivity-upstream-runner
node benchmarks/audit.mjs /tmp/pocket-reactivity-upstream-runner > audit.jsonl
```

These commands describe the prototype runner at this stack layer. Later layers that add binding sources must link those sources too. A release CMake runner can also be passed to the audit script. Solid is the pinned 1.9.13 production client bundle (`IS_DEV = false`), not a development or server build. Native callbacks still execute the shared JS workload. Matching checksums and execution counts rule out skipped benchmark computations; they do not prove untested Solid semantics.
