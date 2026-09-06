#include "graph.h"
#include <stdint.h>
#include <stdlib.h>
static int reserve(NgEdges *edges) {
    if (edges->size < edges->capacity)
        return 0;
    if (edges->capacity > SIZE_MAX / 2 / sizeof(*edges->items))
        return -1;
    size_t capacity = edges->capacity ? edges->capacity * 2 : 4;
    void *items = realloc(edges->items, capacity * sizeof(*edges->items));
    if (!items)
        return -1;
    edges->items = items;
    edges->capacity = capacity;
    return 0;
}
NgNode *ng_node_new(void *data) {
    NgNode *node = calloc(1, sizeof(*node));
    if (node)
        node->data = data;
    return node;
}
int ng_track(NgNode *source, NgNode *observer) {
    if (source->observers.size &&
        source->observers.items[source->observers.size - 1]->observer == observer)
        return 0;
    if (reserve(&source->observers) || reserve(&observer->sources))
        return -1;
    NgEdge *edge = malloc(sizeof(*edge));
    if (!edge)
        return -1;
    *edge = (NgEdge){source, observer, observer->sources.size, source->observers.size};
    source->observers.items[source->observers.size++] = edge;
    observer->sources.items[observer->sources.size++] = edge;
    return 1;
}
static void remove_edge(NgEdge *edge, NgRelease release, void *context) {
    NgNode *source = edge->source, *observer = edge->observer;
    NgEdge *last = source->observers.items[--source->observers.size];
    if (last != edge) {
        source->observers.items[edge->observer_slot] = last;
        last->observer_slot = edge->observer_slot;
    }
    last = observer->sources.items[--observer->sources.size];
    if (last != edge) {
        observer->sources.items[edge->source_slot] = last;
        last->source_slot = edge->source_slot;
    }
    free(edge);
    /* Unlink both sides before releasing host values: release can reenter finalizers. */
    if (release)
        release(source, observer, context);
}
void ng_detach(NgNode *node, NgRelease release, void *context) {
    while (node->sources.size)
        remove_edge(node->sources.items[node->sources.size - 1], release, context);
}
void ng_node_free(NgNode *node, NgRelease release, void *context) {
    ng_detach(node, release, context);
    while (node->observers.size)
        remove_edge(node->observers.items[node->observers.size - 1], release, context);
    free(node->sources.items);
    free(node->observers.items);
    free(node);
}
size_t ng_node_bytes(const NgNode *node) {
    /* Each edge is counted once, at its observer. */
    return sizeof(*node) + (node->sources.capacity + node->observers.capacity) * sizeof(NgEdge *) +
           node->sources.size * sizeof(NgEdge);
}
