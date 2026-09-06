#define _POSIX_C_SOURCE 200809L
#include "host.h"
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
typedef struct {
    uint32_t id;
    double due;
    JSValue fn, args;
} Timer;
typedef struct {
    JSValue promise, reason;
} Rejection;
struct QhHost {
    JSContext *ctx;
    Timer *timers;
    size_t length, capacity;
    uint32_t next_id;
    Rejection *rejections;
    size_t rejected, rejected_capacity;
};
static JSClassID host_class;
static double clock_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000.0 + t.tv_nsec / 1e6;
}
static int grow(void **ptr, size_t *capacity, size_t size, size_t item) {
    if (size < *capacity)
        return 0;
    size_t cap = *capacity ? *capacity * 2 : 8;
    if (cap < *capacity || cap > SIZE_MAX / item)
        return -1;
    void *p = realloc(*ptr, cap * item);
    if (!p)
        return -1;
    *ptr = p;
    *capacity = cap;
    return 0;
}
static void rejection(JSContext *ctx, JSValueConst promise, JSValueConst reason, JS_BOOL handled,
                      void *data) {
    QhHost *h = data;
    for (size_t i = 0; i < h->rejected; i++)
        if (JS_VALUE_GET_PTR(h->rejections[i].promise) == JS_VALUE_GET_PTR(promise)) {
            JS_FreeValue(ctx, h->rejections[i].promise);
            JS_FreeValue(ctx, h->rejections[i].reason);
            h->rejections[i] = h->rejections[--h->rejected];
            break;
        }
    if (!handled) {
        if (grow((void **)&h->rejections, &h->rejected_capacity, h->rejected, sizeof(Rejection)))
            abort();
        h->rejections[h->rejected++] =
            (Rejection){JS_DupValue(ctx, promise), JS_DupValue(ctx, reason)};
    }
}
static JSValue timer(JSContext *ctx, JSValueConst self, int argc, JSValueConst *argv, int cancel,
                     JSValue *data) {
    (void)self;
    QhHost *h = JS_GetOpaque(data[0], host_class);
    if (cancel) {
        uint32_t id = 0;
        if (argc && JS_ToUint32(ctx, &id, argv[0]))
            return JS_EXCEPTION;
        for (size_t i = 0; i < h->length; i++)
            if (h->timers[i].id == id) {
                JS_FreeValue(ctx, h->timers[i].fn);
                JS_FreeValue(ctx, h->timers[i].args);
                h->timers[i] = h->timers[--h->length];
                break;
            }
        return JS_UNDEFINED;
    }
    if (!argc || !JS_IsFunction(ctx, argv[0]))
        return JS_ThrowTypeError(ctx, "timer callback required");
    double delay = 0;
    if (argc > 1 && JS_ToFloat64(ctx, &delay, argv[1]))
        return JS_EXCEPTION;
    if (!(delay >= 0))
        delay = 0;
    if (grow((void **)&h->timers, &h->capacity, h->length, sizeof(Timer)))
        return JS_ThrowOutOfMemory(ctx);
    JSValue args = JS_NewArray(ctx);
    if (JS_IsException(args))
        return args;
    for (int i = 2; i < argc; i++)
        if (JS_SetPropertyUint32(ctx, args, i - 2, JS_DupValue(ctx, argv[i])) < 0) {
            JS_FreeValue(ctx, args);
            return JS_EXCEPTION;
        }
    uint32_t id = ++h->next_id;
    h->timers[h->length++] = (Timer){id, clock_ms() + delay, JS_DupValue(ctx, argv[0]), args};
    return JS_NewUint32(ctx, id);
}
QhHost *qh_install(JSContext *ctx) {
    if (!host_class)
        JS_NewClassID(&host_class);
    JSClassDef definition = {.class_name = "ReactivityTestHost"};
    if (!JS_IsRegisteredClass(JS_GetRuntime(ctx), host_class) &&
        JS_NewClass(JS_GetRuntime(ctx), host_class, &definition) < 0)
        return NULL;
    QhHost *h = calloc(1, sizeof(*h));
    if (!h) {
        JS_ThrowOutOfMemory(ctx);
        return NULL;
    }
    h->ctx = ctx;
    JSValue state = JS_NewObjectClass(ctx, host_class);
    if (JS_IsException(state)) {
        free(h);
        return NULL;
    }
    JS_SetOpaque(state, h);
    JSValue global = JS_GetGlobalObject(ctx);
    JS_SetPropertyStr(ctx, global, "setTimeout", JS_NewCFunctionData(ctx, timer, 2, 0, 1, &state));
    JS_SetPropertyStr(ctx, global, "clearTimeout",
                      JS_NewCFunctionData(ctx, timer, 1, 1, 1, &state));
    JS_FreeValue(ctx, state);
    JS_FreeValue(ctx, global);
    JS_SetHostPromiseRejectionTracker(JS_GetRuntime(ctx), rejection, h);
    const char *source = "globalThis.performance={now:clockMs};globalThis.navigator={};"
                         "globalThis.queueMicrotask=fn=>{Promise.resolve().then(fn)};"
                         "globalThis.MessageChannel=class{constructor(){this.port1={onmessage:null,"
                         "unref(){},close(){}};"
                         "this.port2={postMessage:data=>setTimeout(()=>{if(this.port1.onmessage)"
                         "this.port1.onmessage({data})},0),unref(){},close(){}}}};";
    JSValue result = JS_Eval(ctx, source, strlen(source), "<test host>", JS_EVAL_TYPE_GLOBAL);
    if (JS_IsException(result)) {
        qh_clear(h);
        free(h);
        return NULL;
    }
    JS_FreeValue(ctx, result);
    return h;
}
int qh_drain(QhHost *h) {
    double deadline = clock_ms() + 10000;
    size_t steps = 0;
    while (JS_IsJobPending(JS_GetRuntime(h->ctx)) || h->length) {
        if (++steps > 100000 || clock_ms() > deadline) {
            JS_ThrowRangeError(h->ctx, "test host did not become idle");
            return -1;
        }
        if (JS_IsJobPending(JS_GetRuntime(h->ctx))) {
            JSContext *ctx = NULL;
            if (JS_ExecutePendingJob(JS_GetRuntime(h->ctx), &ctx) < 0) {
                if (ctx != h->ctx)
                    JS_Throw(h->ctx, JS_GetException(ctx));
                return -1;
            }
            continue;
        }
        size_t index = 0;
        for (size_t i = 1; i < h->length; i++)
            if (h->timers[i].due < h->timers[index].due)
                index = i;
        double wait = h->timers[index].due - clock_ms();
        if (wait > 0) {
            if (wait > 10)
                wait = 10;
            struct timespec pause = {0, (long)(wait * 1e6)};
            nanosleep(&pause, NULL);
            continue;
        }
        Timer t = h->timers[index];
        h->timers[index] = h->timers[--h->length];
        JSValue length = JS_GetPropertyStr(h->ctx, t.args, "length");
        uint32_t count = 0;
        JS_ToUint32(h->ctx, &count, length);
        JS_FreeValue(h->ctx, length);
        JSValue *args = count ? malloc(count * sizeof(JSValue)) : NULL;
        if (count && !args) {
            JS_FreeValue(h->ctx, t.fn);
            JS_FreeValue(h->ctx, t.args);
            JS_ThrowOutOfMemory(h->ctx);
            return -1;
        }
        for (uint32_t i = 0; i < count; i++)
            args[i] = JS_GetPropertyUint32(h->ctx, t.args, i);
        JSValue result = JS_Call(h->ctx, t.fn, JS_UNDEFINED, (int)count, args);
        for (uint32_t i = 0; i < count; i++)
            JS_FreeValue(h->ctx, args[i]);
        free(args);
        JS_FreeValue(h->ctx, t.fn);
        JS_FreeValue(h->ctx, t.args);
        if (JS_IsException(result))
            return -1;
        JS_FreeValue(h->ctx, result);
    }
    if (h->rejected) {
        JS_Throw(h->ctx, JS_DupValue(h->ctx, h->rejections[0].reason));
        return -1;
    }
    return 0;
}
void qh_clear(QhHost *h) {
    if (!h)
        return;
    JS_SetHostPromiseRejectionTracker(JS_GetRuntime(h->ctx), NULL, NULL);
    for (size_t i = 0; i < h->length; i++) {
        JS_FreeValue(h->ctx, h->timers[i].fn);
        JS_FreeValue(h->ctx, h->timers[i].args);
    }
    h->length = 0;
    for (size_t i = 0; i < h->rejected; i++) {
        JS_FreeValue(h->ctx, h->rejections[i].promise);
        JS_FreeValue(h->ctx, h->rejections[i].reason);
    }
    h->rejected = 0;
}
void qh_free(QhHost *h) {
    if (h) {
        free(h->timers);
        free(h->rejections);
        free(h);
    }
}
