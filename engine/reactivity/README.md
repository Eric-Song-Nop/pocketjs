# Native reactivity for QuickJS

**This library runs Solid 1.9.13's public client reactive API over a C dependency graph.** It includes the `solid-js/store` API. The production Solid adapter retains JS values, callbacks, ownership, cleanup and high-level scheduling semantics. C owns dependency edges and performs tracking, detachment, invalidation and upstream checks. There is no JS dependency-graph fallback when the native binding is absent.

The earlier number/boolean implementation remains a [separate prototype](PROTOTYPE.md). Its 21–28× audited microbenchmark speedups do not describe the public adapter. **The public adapter measured 1.57–1.69× on dependency-heavy workloads**, with near parity for expensive JS computation. See the [public adapter report and raw data](benchmarks/PUBLIC-RESULTS.md).

The [Linux host campaign](benchmarks/campaigns/2026-09-07-linux/README.md) records 21 CPU/memory configurations, paced response, Note editing replay and ten-minute retention. The full host fan-out result is about 1.7× faster; list/store/app cases show smaller benefits or regressions. The [benchmark implementation](benchmarks/host/README.md) and [design](benchmarks/DESIGN.md) separate measured capabilities from remaining device, display and async provenance work.

## Build and validate

Requirements: C11 compiler, CMake, Node.js/npm, and the pinned QuickJS release. Linux x86_64 is validated; no device or browser performance is claimed.

```sh
curl -L --fail -o /tmp/quickjs-reactivity.tar.xz https://bellard.org/quickjs/quickjs-2025-09-13-2.tar.xz
printf '%s\n' '996c6b5018fc955ad4d06426d0e9cb713685a00c825aa5c0418bd53f7df8b0b4  /tmp/quickjs-reactivity.tar.xz' | sha256sum -c -
tar -xf /tmp/quickjs-reactivity.tar.xz -C /tmp
cd engine/reactivity
npm ci --ignore-scripts
cmake -S . -B build -DQUICKJS_DIR=/tmp/quickjs-2025-09-13 -DCMAKE_BUILD_TYPE=Release
cmake --build build -j4
ctest --test-dir build --output-on-failure
build/reactivity-runner tests/graph-binding.js
npm test
npm run test:public
npm run test:types
npm run --silent bench:public > public-results.jsonl
```

`REACTIVITY_RUNNER` selects another runner. `-DREACTIVITY_BUILD_RUNNER=OFF` builds the C library and C tests without QuickJS. To validate memory lifetimes:

```sh
cmake -S . -B build-asan -DQUICKJS_DIR=/tmp/quickjs-2025-09-13 \
  -DCMAKE_BUILD_TYPE=Debug \
  '-DCMAKE_C_FLAGS=-fsanitize=address,undefined -fno-omit-frame-pointer'
cmake --build build-asan -j4
ASAN_OPTIONS=detect_leaks=1 ctest --test-dir build-asan --output-on-failure
ASAN_OPTIONS=detect_leaks=1 build-asan/reactivity-runner tests/graph-binding.js
ASAN_OPTIONS=detect_leaks=1 REACTIVITY_RUNNER="$PWD/build-asan/reactivity-runner" npm run test:public
```

## Library and host boundary

| Component | Responsibility |
| --- | --- |
| `core/graph.h`, `core/graph.c` | Value-independent C graph; reciprocal edge slots and host release callbacks |
| `bindings/quickjs/native_graph_quickjs.h` | `ng_install(ctx)` registers graph operations; handles participate in QuickJS GC |
| `solid/index.js`, `solid/store.js` | Attributed, generated Solid public API code using the native graph |
| `solid/*.d.ts` | Public types re-exported from pinned Solid 1.9.13 |
| `bindings/quickjs/host.c` | Test runner's job/timer host; not part of the graph library |
| `core/reactivity.*`, `bindings/quickjs/index.js` | Earlier restricted prototype and benchmark baseline |

CMake builds `reactivity` and `reactivity-quickjs` static libraries. An embedding host links the QuickJS binding against the same QuickJS runtime as its context, calls `ng_install(ctx)`, and loads a bundle using `solid/index.js`. It must provide the host job/timer facilities needed by asynchronous APIs. The embedding CTest exercises multiple contexts, multiple runtimes and collection without the test runner host.

The private package exports `@pocketjs/native-reactivity` and `@pocketjs/native-reactivity/store` for explicit imports. A PocketJS bundler can alias `solid-js` and `solid-js/store` to these adapter files; application code continues to import Solid primitives from `solid-js`, while PocketJS runtime/host APIs remain under `@pocketjs/framework/*`. The benchmark adds opt-in host hooks and the `POCKET_BENCH_REACTIVITY` compiler switch. Default production runtime and bundler behavior remain unchanged.

## API and compatibility

[The API inventory](solid/API.md) maps every public reactive function to differential tests. The tests compare behavior traces against the pinned production client implementation, including async and store behavior; runtime export sets must also match. Shared seeded graph tests compare computation counts and results. The generated adapter is checked against the pinned source on every public test run. Attribution and the Solid MIT license are retained.

**Public API coverage is not proof of every possible interaction.** The validated target is Solid 1.9.13's production client behavior on stock QuickJS 2025-09-13. Development hooks, SSR/hydration and DOM rendering are separate contracts. Owner/listener identity is preserved, but internal dependency arrays are replaced by native storage and are not an application API. Specialized selector key maps, transition state and ownership structures remain JS. The C graph has a 1,024-level pending-traversal guard that raises RangeError.

Generic graph nodes and edges are reclaimed through QuickJS GC, unlike the prototype's process-lifetime arena. Both sides of every edge are traced. C state uses independent reference counting to survive arbitrary GC finalizer order. See [graph lifecycle details](core/GRAPH.md).

The runner drains Promise jobs and timers, detects unhandled rejections and timer exceptions, and fails if its event loop exceeds 10 seconds or 100,000 drain steps. Those are test-host limits, not reactive API limits. It is not a browser or a production PocketJS host. A Promise with no jobs or timers can remain unresolved; comparison tests therefore require completion output as well as a successful exit code.

The [stack manifest](STACK.md) identifies the fork-only draft PR chain. No upstream PR, merge, device integration or native UI property binding is included in the final stack.
