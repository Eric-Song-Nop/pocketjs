#ifndef POCKET_NATIVE_GRAPH_H
#define POCKET_NATIVE_GRAPH_H
#include <stddef.h>
typedef struct NgNode NgNode;
typedef struct NgEdge NgEdge;
typedef struct {
    NgEdge **items;
    size_t size, capacity;
} NgEdges;
struct NgNode {
    NgEdges sources, observers;
    void *data;
};
/* An edge occupies reciprocal slots. Removing one edge is O(1). */
struct NgEdge {
    NgNode *source, *observer;
    size_t source_slot, observer_slot;
};
typedef void (*NgRelease)(NgNode *source, NgNode *observer, void *context);
NgNode *ng_node_new(void *data);
/* 1 = new edge, 0 = repeated last subscriber, -1 = allocation failure. */
int ng_track(NgNode *source, NgNode *observer);
void ng_detach(NgNode *, NgRelease, void *context);
void ng_node_free(NgNode *, NgRelease, void *context);
size_t ng_node_bytes(const NgNode *);
#endif
