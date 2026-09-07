# Native reactive API stack

Target: the production client reactive surface of **Solid 1.9.13**, including `solid-js/store`. All PRs target `Eric-Song-Nop/pocketjs`, not `pocket-stack/pocketjs`. Each later PR uses the preceding branch as its base.

| Layer | Branch | Scope |
| --- | --- | --- |
| 1 | `experiment/native-reactivity` | Numeric/boolean experiment, three-way benchmarks and independent build/timing audit |
| 2 | `feat/native-reactivity-graph` | Generic C dependency edges, reciprocal slots, QuickJS GC integration, invalidation and upstream traversal |
| 3 | `feat/native-reactivity-solid` | Pinned Solid public API adapter; C graph replaces JS dependency tracking/traversal; ownership and public API orchestration remain JS |
| 4 | `feat/native-reactivity-public-api` | Async host, public API/store differential tests, declarations, compatibility inventory and full-adapter measurements |
| 5 | `docs/reactivity-benchmark-design` | Production-host benchmark design: compute, memory, causal response, workload protocol and publication gates |
| 6 | `feat/reactivity-host-benchmark` | Linux production QuickJS/UI benchmark, paired graph/list/app replay, response timestamps and allocator diagnostics |
| 7 | `feat/reactivity-load-campaign` | Burst/phase input, per-step oracles, retention samples, async and capacity diagnostics, and host CI |
| 8 | `feat/reactivity-interaction-benchmarks` | Note editing service fixture, isolated selection/filter/partial-update scenes and report generation |

The numeric prototype remains an experiment baseline. It is not the complete API implementation. Layer 3 preserves Solid's high-level code with attribution while replacing dependency operations. That is a native dependency graph with JS public API semantics, not a fallback to Solid's JS graph. Ownership and effect orchestration are not claimed to execute in C. Full-adapter performance must be measured again; the prototype's 21–28× audit ratios do not transfer by assumption.

A layer is complete only after its tests pass and its draft PR exists on the fork. Public API coverage will be recorded by exported function, with unsupported host-specific behavior named. DOM rendering and SSR hydration are separate renderer contracts, not native reactive API coverage. Stores use proxies because that is their public API; signal accessors remain functions.

Fork drafts: [#1](https://github.com/Eric-Song-Nop/pocketjs/pull/1) → [#2](https://github.com/Eric-Song-Nop/pocketjs/pull/2) → [#3](https://github.com/Eric-Song-Nop/pocketjs/pull/3) → [#4](https://github.com/Eric-Song-Nop/pocketjs/pull/4) → [#5](https://github.com/Eric-Song-Nop/pocketjs/pull/5) → [#6](https://github.com/Eric-Song-Nop/pocketjs/pull/6) → [#7](https://github.com/Eric-Song-Nop/pocketjs/pull/7). Each arrow is a PR base dependency, not a merge.

The first four layers implement and validate the library. Layer 5 specifies the [next benchmark campaign](benchmarks/DESIGN.md); it does not implement production host integration or publish new measurements. Release and sanitizer validation for the complete stack is defined in `.github/workflows/native-reactivity.yml`. The [public adapter report](benchmarks/PUBLIC-RESULTS.md) is the applicable performance result for the complete API surface; the prototype audit remains separate.
