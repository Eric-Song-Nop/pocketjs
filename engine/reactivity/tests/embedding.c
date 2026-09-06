#include "native_graph_quickjs.h"
#include <assert.h>
#include <string.h>
static void check(JSContext *ctx) {
    assert(ng_install(ctx) >= 0);
    const char *source = "(()=>{const base=nativeGraph.collect().nodes;for(let "
                         "i=0;i<100;i++){const a={},b={};nativeGraph.track(a,b)}return base})()";
    JSValue value = JS_Eval(ctx, source, strlen(source), "<embedding>", JS_EVAL_TYPE_GLOBAL);
    assert(!JS_IsException(value));
    JS_FreeValue(ctx, value);
    source = "nativeGraph.collect().nodes";
    value = JS_Eval(ctx, source, strlen(source), "<embedding>", JS_EVAL_TYPE_GLOBAL);
    int32_t nodes = -1;
    assert(JS_ToInt32(ctx, &nodes, value) == 0 && nodes == 0);
    JS_FreeValue(ctx, value);
}
int main(void) {
    for (int i = 0; i < 2; i++) {
        JSRuntime *rt = JS_NewRuntime();
        assert(rt);
        JSContext *a = JS_NewContext(rt), *b = JS_NewContext(rt);
        assert(a && b);
        check(a);
        check(b);
        JS_FreeContext(a);
        JS_RunGC(rt);
        check(b);
        JS_FreeContext(b);
        JS_FreeRuntime(rt);
    }
    return 0;
}
