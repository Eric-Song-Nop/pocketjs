#include "graph.h"
#include <assert.h>
static void release(NgNode *s, NgNode *o, void *data) {
    (void)s;
    (void)o;
    (*(int *)data)++;
}
int main(void) {
    int released = 0;
    NgNode *source = ng_node_new(0), *a = ng_node_new(0), *b = ng_node_new(0);
    assert(source && a && b);
    assert(ng_track(source, a) == 1);
    assert(ng_track(source, a) == 0);
    assert(ng_track(source, b) == 1);
    assert(ng_track(source, a) == 1);
    assert(source->observers.size == 3 && a->sources.size == 2);
    ng_detach(b, release, &released);
    assert(source->observers.size == 2 && b->sources.size == 0 && released == 1);
    assert(source->observers.items[1]->observer == a);
    ng_node_free(source, release, &released);
    assert(a->sources.size == 0 && released == 3);
    ng_node_free(a, release, &released);
    ng_node_free(b, release, &released);
    return 0;
}
