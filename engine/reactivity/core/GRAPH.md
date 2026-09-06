# Generic native dependency graph

`graph.h` is independent of QuickJS and reactive value types. `NgNode.data` is a borrowed host pointer. Every edge records a source slot and observer slot, allowing **O(1) edge removal** by swapping each vector's last edge into the removed slot. Consecutive duplicate reads share an edge, matching the selected Solid version's tracking rule.

`ng_track` returns 1 for a new edge, 0 for an existing final subscriber, and -1 on allocation failure. A host acquires its references only after a new edge succeeds. `ng_detach` removes incoming edges; `ng_node_free` removes all edges and vector capacity. The release callback runs after both sides are unlinked, so host reference release can trigger other finalizers. Node pointers must remain valid during each call; the API is single-threaded.

The QuickJS binding stores a private-symbol handle on each internal reactive node object. **Both ends of every edge own a QuickJS reference.** Class `gc_mark` callbacks expose those references to cycle collection. Finalizers unlink edges and release node storage; native state has an independent C reference count because QuickJS can finalize members of an unreachable cycle in any order. This removes the prototype's process-lifetime node arena limitation.

`nativeGraph` exposes tracking, detachment, subscriber detection, invalidation, upstream checks and diagnostic collection/statistics. Invalidation and upstream traversal operate on the native graph, reading scheduling flags from Solid's internal node objects. Values, callbacks, owner cleanup and effect queues remain in JavaScript. Queue writes and callback invocations propagate QuickJS exceptions. Traversal deeper than 1,024 pending levels raises a RangeError instead of overflowing the C stack. Stats account for native state, live nodes, edge records and allocated vector capacity; they exclude QuickJS objects and allocator headers.

Validation commands (after building the runner):

```sh
ctest --test-dir build --output-on-failure
build/reactivity-runner tests/graph-binding.js
ASAN_OPTIONS=detect_leaks=1 build-asan/reactivity-runner tests/graph-binding.js
```
