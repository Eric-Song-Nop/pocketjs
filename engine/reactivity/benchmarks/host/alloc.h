#ifndef BENCH_ALLOC_H
#define BENCH_ALLOC_H
#include <stddef.h>
void *graph_malloc(size_t);
void *graph_calloc(size_t, size_t);
void *graph_realloc(void *, size_t);
void graph_free(void *);
#endif
