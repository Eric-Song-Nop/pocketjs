# Public API adapter measurements

**The complete public API adapter does not retain the numeric prototype's 21–28× speedup.** The measured dependency-heavy ratios are 1.57–1.69× in this build. Values, owner structures, batching, effects, transitions and high-level API orchestration remain JS; C handles the generic dependency graph. The prototype also had a C scheduler and restricted values. These are different implementations.

Run date: 2026-09-07. Linux x86_64, GCC 16.2.1, QuickJS 2025-09-13 (`-O3 -DNDEBUG -fwrapv`), Solid 1.9.13 production client. Same 100-update warmup and 2,000-update workload as the prototype, three fresh-process repetitions with order rotated. No CPU pinning or power governor controls.

**All 36 runs matched computation counts, observer counts and checksums.** Cells are medians of three process-level medians; native p95 is the median of three p95 values. [Raw JSONL](results-public-linux-x64.jsonl) includes JS heap snapshots and separate native graph byte/node/edge/call statistics. To account for both native implementations in the runner, add `graphAfter.bytes` to the original `after.nativeBytes`; the latter counts only the numeric prototype graph.

| Workload | Solid median µs | Native public median µs | Native public p95 µs | Solid/native |
| --- | ---: | ---: | ---: | ---: |
| untracked | 15.52 | 15.22 | 18.74 | 1.02× |
| fanout | 654.02 | 392.14 | 431.81 | 1.67× |
| equality | 373.64 | 237.54 | 254.46 | 1.57× |
| chain | 388.10 | 244.02 | 282.66 | 1.59× |
| branch | 14.49 | 8.59 | 8.76 | 1.69× |
| expensive | 163.35 | 161.05 | 169.93 | 1.01× |

Reproduce with `REACTIVITY_RUNNER=/path/to/reactivity-runner npm run --silent bench:public` from `engine/reactivity/`. The original [prototype report](RESULTS.md) and [independent audit](AUDIT.md) remain historical evidence for that restricted implementation. They are not estimates for this adapter.

These fixed-graph desktop microbenchmarks do not establish UI frame time, device performance, creation/disposal throughput or browser performance. The public adapter now participates in QuickJS cycle collection; its disposal/churn tests cover reclamation behavior, not a throughput guarantee. No runtime migration or native UI binding is part of this stack.
