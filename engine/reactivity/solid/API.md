# Solid 1.9.13 public reactive API inventory

**Every function in the public reactive modules is exported by the native adapter and exercised by differential tests.** The store entry point is included. Types forward the pinned Solid declarations and are checked with accepted and rejected usage examples. Tests require exact matching traces and export sets; no test imports Solid as an execution fallback for the native variant.

| Public functions | Differential test coverage |
| --- | --- |
| `createSignal`, `createMemo`, `createComputed`, `createRoot` | `semantics.js`, `solid-core.js`: dynamic branches, diamonds, seeded graph counts, arbitrary values, comparators, memo previous value, ownership, disposal |
| `batch`, `untrack`, `createEffect`, `createRenderEffect`, `onMount` | `solid-core.js`: initial ordering, batching, reads within batches and suppressed tracking |
| `onCleanup`, `getOwner`, `getListener`, `runWithOwner` | `solid-core.js`: cleanup order, scopes and native collection after churn |
| `catchError`, `onError` | `solid-core.js`, `solid-helpers.js`: computation errors and owner handlers |
| `on`, `createReaction`, `createSelector` | `solid-core.js`: explicit/deferred dependencies, one-shot invalidation and keyed subscriptions |
| `createContext`, `useContext`, `children` | `solid-core.js`: provider/default context and reactive child resolution |
| `createResource` | `solid-async.js`, `solid-helpers.js`: pending/ready/error state, stale results, mutate, refetch and Suspense/transition interaction |
| `createDeferred`, `requestCallback`, `cancelCallback`, `enableScheduling` | `solid-async.js`: host scheduling, coalescing, cancellation and scheduled transitions |
| `startTransition`, `useTransition` | `solid-async.js`, `solid-helpers.js`: completion, effects, pending state and retained Suspense content |
| `observable`, `from`, `enableExternalSource` | `solid-async.js`: subscription updates, unsubscribe/dispose and external invalidation |
| `mapArray`, `indexArray` | `solid-helpers.js`: keyed identity, index accessors, cleanup, fallback and positional updates |
| `equalFn` | `solid-helpers.js`: signed-zero and NaN behavior |
| `createStore`, `createMutable`, `modifyMutable`, `reconcile`, `produce`, `unwrap` | `solid-store.js`: path writes, predicates, updater functions, keyed reconciliation, proxy identity, deletion and array changes |

The generated adapter also preserves the client helper exports `createComponent`, `createUniqueId`, `mergeProps`, `splitProps`, `For`, `Index`, `Show`, `Switch`, `Match`, `ErrorBoundary`, `resetErrorBoundaries`, `Suspense`, `SuspenseList` and `lazy`. `solid-helpers.js` exercises them without a DOM renderer. Export-set comparison covers the symbols and production `DEV` value. The store's `$RAW` identity is tested. `enableHydration` and `sharedConfig` remain exported for source compatibility, but SSR/hydration behavior is not validated by this native reactive library.

The adapter preserves the pinned JS implementations of public APIs and high-level coordination, replacing dependency operations with C. Native graph calls and collection are asserted in the native tests. That yields coverage of the public API surface and selected cross-API behavior, not an exhaustive proof of all Solid programs, nor a claim that ownership, selectors or resource orchestration execute in C. Internal dependency-array inspection is incompatible with native graph storage. Development instrumentation and renderer-specific contracts are outside this production-client target.
