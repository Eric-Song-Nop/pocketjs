#ifndef POCKET_QJS_NATIVE_GRAPH_H
#define POCKET_QJS_NATIVE_GRAPH_H
#include "quickjs.h"
/* Creates an independent binding state. Handles participate in QuickJS cycle GC. */
int ng_install(JSContext *ctx);
#endif
