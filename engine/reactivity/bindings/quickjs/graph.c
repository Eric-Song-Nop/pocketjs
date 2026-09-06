#include "native_graph_quickjs.h"
#include "../../core/graph.h"
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
typedef struct Handle Handle;
typedef struct {
    JSAtom key;
    size_t nodes, edges, calls, callbacks, references;
    Handle *head;
} Binding;
struct Handle {
    NgNode *node;
    JSValue owner, state;
    Binding *binding;
    Handle *previous, *next;
};
static JSClassID state_class, node_class;
static Handle *handle(NgNode *n) { return n->data; }
static void release_edge(NgNode *source, NgNode *observer, void *data) {
    JSRuntime *rt = data;
    JSValue s = handle(source)->owner, o = handle(observer)->owner;
    handle(source)->binding->edges--;
    JS_FreeValueRT(rt, s);
    JS_FreeValueRT(rt, o);
}
static void node_finalizer(JSRuntime *rt, JSValue value) {
    Handle *h = JS_GetOpaque(value, node_class);
    if (!h)
        return;
    JS_SetOpaque(value, NULL);
    if (h->previous)
        h->previous->next = h->next;
    else
        h->binding->head = h->next;
    if (h->next)
        h->next->previous = h->previous;
    ng_node_free(h->node, release_edge, rt);
    h->binding->nodes--;
    JS_FreeValueRT(rt, h->owner);
    JS_FreeValueRT(rt, h->state);
    if (--h->binding->references == 0)
        free(h->binding);
    free(h);
}
static void node_mark(JSRuntime *rt, JSValueConst value, JS_MarkFunc *mark) {
    Handle *h = JS_GetOpaque(value, node_class);
    if (!h)
        return;
    JS_MarkValue(rt, h->owner, mark);
    JS_MarkValue(rt, h->state, mark);
    for (size_t i = 0; i < h->node->sources.size; ++i)
        JS_MarkValue(rt, handle(h->node->sources.items[i]->source)->owner, mark);
    for (size_t i = 0; i < h->node->observers.size; ++i)
        JS_MarkValue(rt, handle(h->node->observers.items[i]->observer)->owner, mark);
}
static void state_finalizer(JSRuntime *rt, JSValue value) {
    Binding *b = JS_GetOpaque(value, state_class);
    if (b) {
        JS_FreeAtomRT(rt, b->key);
        if (--b->references == 0)
            free(b);
    }
}
static NgNode *get_node(JSContext *ctx, JSValue state, JSValueConst owner, int create) {
    Binding *b = JS_GetOpaque(state, state_class);
    JSValue value = JS_GetProperty(ctx, owner, b->key);
    if (JS_IsException(value))
        return NULL;
    Handle *h = JS_GetOpaque(value, node_class);
    JS_FreeValue(ctx, value);
    if (h || !create)
        return h ? h->node : NULL;
    h = calloc(1, sizeof(*h));
    if (!h) {
        JS_ThrowOutOfMemory(ctx);
        return NULL;
    }
    h->node = ng_node_new(h);
    if (!h->node) {
        free(h);
        JS_ThrowOutOfMemory(ctx);
        return NULL;
    }
    value = JS_NewObjectClass(ctx, node_class);
    if (JS_IsException(value)) {
        ng_node_free(h->node, NULL, NULL);
        free(h);
        return NULL;
    }
    h->owner = JS_DupValue(ctx, owner);
    h->state = JS_DupValue(ctx, state);
    h->binding = b;
    h->next = b->head;
    if (b->head)
        b->head->previous = h;
    b->head = h;
    b->nodes++;
    b->references++;
    JS_SetOpaque(value, h);
    if (JS_DefinePropertyValue(ctx, owner, b->key, value, 0) < 0)
        return NULL;
    return h->node;
}
static int integer(JSContext *ctx, JSValueConst object, const char *name) {
    JSValue v = JS_GetPropertyStr(ctx, object, name);
    int32_t result = 0;
    if (!JS_IsUndefined(v) && !JS_IsNull(v))
        JS_ToInt32(ctx, &result, v);
    JS_FreeValue(ctx, v);
    return result;
}
static double number(JSContext *ctx, JSValueConst object, const char *name) {
    JSValue value = JS_GetPropertyStr(ctx, object, name);
    double result = 0;
    if (!JS_IsUndefined(value) && !JS_IsNull(value))
        JS_ToFloat64(ctx, &result, value);
    JS_FreeValue(ctx, value);
    return result;
}
static int set_state(JSContext *ctx, JSValueConst owner, int transition, int state) {
    return JS_SetPropertyStr(ctx, owner, transition ? "tState" : "state", JS_NewInt32(ctx, state));
}
static int enqueue(JSContext *ctx, JSValueConst queue, JSValueConst owner) {
    uint32_t length = 0;
    JSValue v = JS_GetPropertyStr(ctx, queue, "length");
    int error = JS_ToUint32(ctx, &length, v);
    JS_FreeValue(ctx, v);
    if (error)
        return -1;
    return JS_SetPropertyUint32(ctx, queue, length, JS_DupValue(ctx, owner));
}
static int downstream(JSContext *ctx, NgNode *node, int transition, JSValueConst updates,
                      JSValueConst effects, unsigned depth) {
    if (depth > 1024) {
        JS_ThrowRangeError(ctx, "native dependency traversal depth exceeded");
        return -1;
    }
    for (size_t i = 0; i < node->observers.size; ++i) {
        NgNode *o = node->observers.items[i]->observer;
        JSValue owner = handle(o)->owner;
        if (!integer(ctx, owner, transition ? "tState" : "state")) {
            if (set_state(ctx, owner, transition, 2) < 0 ||
                enqueue(ctx, integer(ctx, owner, "pure") ? updates : effects, owner) < 0)
                return -1;
            if (downstream(ctx, o, transition, updates, effects, depth + 1) < 0)
                return -1;
        }
    }
    return JS_HasException(ctx) ? -1 : 0;
}
static int upstream(JSContext *ctx, JSValue state, NgNode *node, JSValueConst ignore,
                    int transition, double time, JSValueConst run_top, unsigned depth) {
    if (depth > 1024) {
        JS_ThrowRangeError(ctx, "native dependency traversal depth exceeded");
        return -1;
    }
    if (set_state(ctx, handle(node)->owner, transition, 0) < 0)
        return -1;
    for (size_t i = 0; i < node->sources.size; ++i) {
        NgNode *s = node->sources.items[i]->source;
        JSValue owner = JS_DupValue(ctx, handle(s)->owner);
        if (integer(ctx, owner, "sources")) {
            int dirty = integer(ctx, owner, transition ? "tState" : "state");
            if (dirty == 1 &&
                (!JS_IsObject(ignore) || JS_VALUE_GET_PTR(owner) != JS_VALUE_GET_PTR(ignore)) &&
                (!number(ctx, owner, "updatedAt") || number(ctx, owner, "updatedAt") < time)) {
                Binding *b = JS_GetOpaque(state, state_class);
                b->callbacks++;
                JSValue result = JS_Call(ctx, run_top, JS_UNDEFINED, 1, &owner);
                JS_FreeValue(ctx, owner);
                if (JS_IsException(result))
                    return -1;
                JS_FreeValue(ctx, result);
            } else {
                int error = dirty == 2 ? upstream(ctx, state, s, ignore, transition, time, run_top,
                                                  depth + 1)
                                       : 0;
                JS_FreeValue(ctx, owner);
                if (error < 0)
                    return -1;
            }
        } else
            JS_FreeValue(ctx, owner);
    }
    return JS_HasException(ctx) ? -1 : 0;
}
static JSValue operation(JSContext *ctx, JSValueConst self, int argc, JSValueConst *argv, int op,
                         JSValue *data) {
    (void)self;
    Binding *b = JS_GetOpaque(data[0], state_class);
    b->calls++;
    if (op == 5 || op == 6) {
        if (op == 6)
            JS_RunGC(JS_GetRuntime(ctx));
        size_t bytes = sizeof(*b);
        for (Handle *h = b->head; h; h = h->next)
            bytes += sizeof(*h) + ng_node_bytes(h->node);
        JSValue result = JS_NewObject(ctx);
        JS_SetPropertyStr(ctx, result, "bytes", JS_NewFloat64(ctx, bytes));
        JS_SetPropertyStr(ctx, result, "nodes", JS_NewFloat64(ctx, b->nodes));
        JS_SetPropertyStr(ctx, result, "edges", JS_NewFloat64(ctx, b->edges));
        JS_SetPropertyStr(ctx, result, "calls", JS_NewFloat64(ctx, b->calls));
        JS_SetPropertyStr(ctx, result, "callbacks", JS_NewFloat64(ctx, b->callbacks));
        return result;
    }
    if (argc < (op == 0 ? 2 : op == 3 ? 5 : op == 4 ? 5 : 1))
        return JS_ThrowTypeError(ctx, "native graph argument count");
    NgNode *node = get_node(ctx, data[0], argv[0], op == 0);
    if (!node)
        return JS_HasException(ctx) ? JS_EXCEPTION : op == 2 ? JS_FALSE : JS_UNDEFINED;
    if (op == 0) {
        NgNode *observer = get_node(ctx, data[0], argv[1], 1);
        if (!observer)
            return JS_EXCEPTION;
        int added = ng_track(node, observer);
        if (added < 0)
            return JS_ThrowOutOfMemory(ctx);
        if (added) {
            JS_DupValue(ctx, argv[0]);
            JS_DupValue(ctx, argv[1]);
            b->edges++;
        }
        if (JS_SetPropertyStr(ctx, argv[1], "sources", JS_TRUE) < 0)
            return JS_EXCEPTION;
    } else if (op == 1)
        ng_detach(node, release_edge, JS_GetRuntime(ctx));
    else if (op == 2)
        return JS_NewBool(ctx, node->observers.size != 0);
    else if (op == 3) {
        int transition = JS_ToBool(ctx, argv[1]);
        for (size_t i = 0; i < node->observers.size; ++i) {
            NgNode *o = node->observers.items[i]->observer;
            JSValue owner = handle(o)->owner;
            if (transition) {
                JSValue has = JS_GetPropertyStr(ctx, argv[4], "has");
                JSValue contains = JS_Call(ctx, has, argv[4], 1, &owner);
                JS_FreeValue(ctx, has);
                if (JS_IsException(contains))
                    return JS_EXCEPTION;
                int skip = JS_ToBool(ctx, contains);
                JS_FreeValue(ctx, contains);
                if (skip)
                    continue;
            }
            if (!integer(ctx, owner, transition ? "tState" : "state")) {
                if (enqueue(ctx, integer(ctx, owner, "pure") ? argv[2] : argv[3], owner) < 0 ||
                    downstream(ctx, o, transition, argv[2], argv[3], 0) < 0)
                    return JS_EXCEPTION;
            }
            if (set_state(ctx, owner, transition, 1) < 0)
                return JS_EXCEPTION;
        }
    } else if (op == 4) {
        double time;
        if (JS_ToFloat64(ctx, &time, argv[3]))
            return JS_EXCEPTION;
        if (upstream(ctx, data[0], node, argv[1], JS_ToBool(ctx, argv[2]), time, argv[4], 0) < 0)
            return JS_EXCEPTION;
    }
    return JS_HasException(ctx) ? JS_EXCEPTION : JS_UNDEFINED;
}
int ng_install(JSContext *ctx) {
    if (!state_class) {
        JS_NewClassID(&state_class);
        JS_NewClassID(&node_class);
    }
    JSClassDef sd = {.class_name = "NativeGraphState", .finalizer = state_finalizer};
    JSClassDef nd = {
        .class_name = "NativeGraphNode", .finalizer = node_finalizer, .gc_mark = node_mark};
    if ((!JS_IsRegisteredClass(JS_GetRuntime(ctx), state_class) &&
         JS_NewClass(JS_GetRuntime(ctx), state_class, &sd) < 0) ||
        (!JS_IsRegisteredClass(JS_GetRuntime(ctx), node_class) &&
         JS_NewClass(JS_GetRuntime(ctx), node_class, &nd) < 0))
        return -1;
    Binding *b = calloc(1, sizeof(*b));
    if (!b) {
        JS_ThrowOutOfMemory(ctx);
        return -1;
    }
    const char *code = "Symbol('native dependencies')";
    JSValue symbol = JS_Eval(ctx, code, strlen(code), "<native graph>", JS_EVAL_TYPE_GLOBAL);
    if (JS_IsException(symbol)) {
        free(b);
        return -1;
    }
    b->references = 1;
    b->key = JS_ValueToAtom(ctx, symbol);
    JS_FreeValue(ctx, symbol);
    JSValue state = JS_NewObjectClass(ctx, state_class);
    if (JS_IsException(state)) {
        JS_FreeAtom(ctx, b->key);
        free(b);
        return -1;
    }
    JS_SetOpaque(state, b);
    JSValue api = JS_NewObject(ctx);
    const char *names[] = {"track",    "detach", "hasObservers", "notify",
                           "upstream", "stats",  "collect"};
    for (int i = 0; i < 7; ++i)
        JS_SetPropertyStr(ctx, api, names[i], JS_NewCFunctionData(ctx, operation, 0, i, 1, &state));
    JS_FreeValue(ctx, state);
    JSValue global = JS_GetGlobalObject(ctx);
    int error = JS_SetPropertyStr(ctx, global, "nativeGraph", api);
    JS_FreeValue(ctx, global);
    return error;
}
