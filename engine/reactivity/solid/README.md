# Solid public API on the native graph

`index.js` derives from Solid 1.9.13's production client runtime under the adjacent MIT license. `tools/generate-solid.mjs` replaces five dependency-related blocks and preserves the public API implementation. `--check` verifies that the committed adapter matches the pinned source and patch. The adapter fails at import if the QuickJS native graph binding is missing; there is no JS graph fallback.

**C performs dependency edge tracking, detachment, subscriber invalidation, pending propagation and upstream checks.** JS retains reactive values, custom equality functions, callbacks, owner/cleanup structures, batching/effect orchestration, transition state, resource coordination and high-level helpers. Specialized selector key maps also remain JS. This is a native graph with a Solid public API adapter, not a claim that all Solid runtime code is in C.

The public node inspection functions return the owner/listener objects used by the adapter. Dependency internals differ: `sources` is an internal marker, and actual sources/subscribers live in C. Application code must not inspect internal dependency arrays. Public accessors accept arbitrary JS values, including objects, functions, symbols and BigInt. Stores will use their existing proxy API over native-backed signals.

Synchronous differential tests compare arbitrary values, custom comparators, batching, effects and render-effect ordering, memo reads within batches, cleanup, owner restoration, errors, explicit dependencies, reactions, selectors, context and child resolution. The original branch/diamond/random graph suite also passes. A 300-root churn check proves that this adapter uses the native graph and that live nodes/edges return to their prior counts after collection.

```sh
node tools/generate-solid.mjs --check
REACTIVITY_RUNNER=/path/to/reactivity-runner node tools/compare.mjs
```

The [public API inventory](API.md) covers the completed stack's reactive and store exports. Async/store and host tests run through `npm run test:public`; the [public adapter report](../benchmarks/PUBLIC-RESULTS.md) records its measured performance. The earlier numeric prototype is a separate implementation and its measured speedups do not apply to this adapter by assumption.
