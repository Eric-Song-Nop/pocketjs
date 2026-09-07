#define _POSIX_C_SOURCE 200809L
#include "quickjs.h"
#include "pocket_runtime.h"
#include "native_graph_quickjs.h"
#include "alloc.h"
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>
#include <time.h>
#include <pthread.h>
#include <stdatomic.h>
#include <sys/resource.h>
#include <assert.h>
#include <limits.h>

#ifndef BENCH_MEMORY
#define BENCH_MEMORY 1
#endif

typedef struct
{
    size_t live, peak, allocated, allocations, frees;
} Domain;
typedef union {
    max_align_t align;
    struct
    {
        size_t size;
        int domain;
    } v;
} Header;
static Domain domains[3];
static size_t total, peak;
static int accounting = 1;
static int timing = 1;
static void *allocate(void *ptr, size_t size, int d)
{
    if (!BENCH_MEMORY)
    {
        if (!size)
        {
            free(ptr);
            return NULL;
        }
        return realloc(ptr, size);
    }
    Header *old = ptr ? (Header *)ptr - 1 : NULL;
    size_t previous = old ? old->v.size : 0;
    if (old)
        assert(old->v.domain == d);
    if (!size)
    {
        if (old)
        {
            domains[d].live -= previous;
            total -= previous;
            domains[d].frees++;
            free(old);
        }
        return NULL;
    }
    if (size > SIZE_MAX - sizeof(Header))
        return NULL;
    Header *h = realloc(old, sizeof(Header) + size);
    if (!h)
        return NULL;
    h->v.size = size;
    h->v.domain = d;
    domains[d].live += size;
    domains[d].live -= previous;
    total += size;
    total -= previous;
    if (accounting)
    {
        domains[d].allocated += size;
        domains[d].allocations++;
        if (domains[d].live > domains[d].peak)
            domains[d].peak = domains[d].live;
        if (total > peak)
            peak = total;
    }
    return h + 1;
}
void *graph_malloc(size_t n)
{
    return allocate(NULL, n, 1);
}
void *graph_calloc(size_t n, size_t s)
{
    if (s && n > SIZE_MAX / s)
        return NULL;
    void *p = graph_malloc(n * s);
    if (p)
        memset(p, 0, n * s);
    return p;
}
void *graph_realloc(void *p, size_t n)
{
    return allocate(p, n, 1);
}
void graph_free(void *p)
{
    allocate(p, 0, 1);
}
void *pocket_host_alloc(size_t n)
{
    return allocate(NULL, n, 2);
}
void *pocket_host_realloc(void *p, size_t n)
{
    return allocate(p, n, 2);
}
void pocket_host_free(void *p)
{
    allocate(p, 0, 2);
}
void rust_eh_personality(void)
{
    abort();
}
static void *qm(JSMallocState *s, size_t n)
{
    if (n > s->malloc_limit - s->malloc_size)
        return NULL;
    void *p = allocate(NULL, n, 0);
    if (p)
    {
        s->malloc_count++;
        s->malloc_size += n;
    }
    return p;
}
static void qf(JSMallocState *s, void *p)
{
    if (p)
    {
        s->malloc_count--;
        s->malloc_size -= ((Header *)p - 1)->v.size;
    }
    allocate(p, 0, 0);
}
static void *qr(JSMallocState *s, void *p, size_t n)
{
    if (!p)
        return qm(s, n);
    if (!n)
    {
        qf(s, p);
        return NULL;
    }
    size_t old = ((Header *)p - 1)->v.size;
    if (n > old && n - old > s->malloc_limit - s->malloc_size)
        return NULL;
    void *v = allocate(p, n, 0);
    if (v)
        s->malloc_size = s->malloc_size - old + n;
    return v;
}
static size_t qu(const void *p)
{
    return p ? ((const Header *)p - 1)->v.size : 0;
}
static JSRuntime *rt;
static uint64_t clock_ns(clockid_t c)
{
    struct timespec t;
    if (clock_gettime(c, &t))
        abort();
    return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}
static uint64_t wall(void)
{
    return clock_ns(CLOCK_MONOTONIC);
}
static uint64_t cpu(void)
{
    return clock_ns(CLOCK_THREAD_CPUTIME_ID);
}
static uint64_t stages[5], stage_start;
static int stage;
void pocket_bench_stage(int next)
{
    if (!timing)
        return;
    uint64_t t = cpu();
    if (stage_start)
        stages[stage] += t - stage_start;
    stage_start = t;
    stage = next;
}
size_t pocket_bench_stack_limit(void)
{
    const char *s = getenv("BENCH_STACK_BYTES");
    return s ? strtoull(s, NULL, 10) : 2 * 1024 * 1024;
}
JSRuntime *pocket_bench_runtime(void)
{
    const JSMallocFunctions f = {qm, qf, qr, qu};
    return rt = BENCH_MEMORY ? JS_NewRuntime2(&f, NULL) : JS_NewRuntime();
}

typedef struct
{
    uint64_t planned, ingress, dispatch, begin, end, memo, observer, ui, release, settled, cpu;
    int result, answer;
} Event;
static Event *events, *current;
static int trace, native_backend;
static uint64_t ui_writes;
void pocket_bench_ui_write(void)
{
    ui_writes++;
    if (current && trace)
        current->ui = wall();
}
static JSValue marker(JSContext *ctx, JSValueConst self, int argc, JSValueConst *argv)
{
    (void)self;
    int32_t m = 0;
    if (argc)
        JS_ToInt32(ctx, &m, argv[0]);
    if (current && trace)
    {
        uint64_t t = wall();
        switch (m)
        {
        case 0:
            current->begin = t;
            break;
        case 1:
            current->memo = t;
            break;
        case 2:
            current->observer = t;
            break;
        case 3:
            /* The native UI hook owns this timestamp; a JS mirror wrapper
             * must not overwrite the native setter completion boundary. */
            break;
        case 4:
            current->release = t;
            break;
        case 5:
            current->end = t;
            break;
        }
    }

    return JS_UNDEFINED;
}
#ifdef BENCH_NOTE
extern int bench_note_install(JSContext *, JSValue);
extern int bench_note_frame(int, int);
extern int bench_note_verify(int);
#endif
int pocket_bench_install(JSContext *ctx)
{
    if (native_backend && ng_install(ctx) < 0)
        return -1;
    JSValue g = JS_GetGlobalObject(ctx);
#ifdef BENCH_NOTE
    if (bench_note_install(ctx, g) < 0)
    {
        JS_FreeValue(ctx, g);
        return -1;
    }
#endif
    int rc = JS_SetPropertyStr(ctx, g, "benchMark", JS_NewCFunction(ctx, marker, "benchMark", 1));
    JS_FreeValue(ctx, g);
    return rc;
}
static char *read_file(const char *path, size_t *size)
{
    FILE *f = fopen(path, "rb");
    if (!f)
    {
        perror(path);
        exit(1);
    }
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    rewind(f);
    char *p = malloc((size_t)n + 1);
    if (!p || fread(p, 1, n, f) != (size_t)n)
        exit(1);
    p[n] = 0;
    fclose(f);
    *size = n;
    return p;
}
static void check(int ok)
{
    if (!ok)
    {
        fprintf(stderr, "%s\n", pocket_runtime_error());
        exit(1);
    }
}
static void sleep_until(uint64_t t)
{
    struct timespec ts = {(time_t)(t / 1000000000), (long)(t % 1000000000)};
    while (clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &ts, NULL) == 4)
    {
    }
}
static atomic_int available;
static int count;
static uint64_t origin, spacing;
static unsigned burst = 1;
static void *producer(void *unused)
{
    (void)unused;
    for (int i = 0; i < count; i++)
    {
        events[i].planned = origin + (uint64_t)(i / burst) * burst * spacing;
        sleep_until(events[i].planned);
        events[i].ingress = wall();
        atomic_store_explicit(&available, i + 1, memory_order_release);
    }
    return NULL;
}
static void snapshot(const char *name)
{
    printf("{\"record_kind\":\"memory\",\"phase\":\"%s\",\"available\":%s,\"total_live\":%zu,\"total_peak\":%zu,"
           "\"domains\":[",
           name, BENCH_MEMORY ? "true" : "false", total, peak);
    for (int d = 0; d < 3; d++)
        printf("%s{\"live\":%zu,\"peak\":%zu,\"allocated\":%zu,\"allocations\":%zu,\"frees\":%zu}", d ? "," : "",
               domains[d].live, domains[d].peak, domains[d].allocated, domains[d].allocations, domains[d].frees);
    puts("]}");
}
int main(int argc, char **argv)
{
    if (argc == 2 && !strcmp(argv[1], "--self-test"))
    {
        void *a = allocate(NULL, 16, 0), *b = allocate(NULL, 32, 1);
        assert(total == 48 && peak == 48);
        a = allocate(a, 64, 0);
        assert(total == 96 && peak == 96 && domains[0].allocated == 80);
        allocate(b, 0, 1);
        allocate(a, 0, 0);
        assert(total == 0);
        assert(graph_calloc(SIZE_MAX, 2) == NULL);
        JSMallocState state = {.malloc_limit = 32};
        a = qm(&state, 16);
        assert(a && state.malloc_count == 1 && state.malloc_size == 16);
        assert(qr(&state, a, 64) == NULL && state.malloc_size == 16);
        qf(&state, a);
        assert(state.malloc_count == 0 && state.malloc_size == 0);
        puts("allocator accounting and limit invariants passed");
        return 0;
    }
    if (argc != 10)
    {
        fprintf(stderr, "runner bundle pack solid|native iterations size trace(0|1) replay|isolated|paced|app seed\n");
        return 2;
    }
    native_backend = !strcmp(argv[3], "native");
    count = atoi(argv[4]);
    int size = atoi(argv[5]);
    trace = atoi(argv[6]);
    const char *mode = argv[7];
    int seed = atoi(argv[8]);
    /* argv[9] is offered operations/second; zero uses deterministic dispatch. */
    double rate = atof(argv[9]);
    if (count < 1 || count > 1000000 || size < 1 || rate < 0)
        return 2;
    int paced = !strcmp(mode, "paced"), app = !strcmp(mode, "app");
    timing = trace != 0;
    if (strcmp(mode, "replay") && strcmp(mode, "isolated") && !paced && !app)
        return 2;
    typedef struct
    {
        int operation;
        size_t live[3], total;
    } Retention;
    Retention *retention = calloc((size_t)count / 100 + 1, sizeof(*retention));
    size_t retention_count = 0;
    const char *burst_env = getenv("BENCH_BURST");
    if (burst_env)
    {
        long b = strtol(burst_env, NULL, 10);
        if (b < 1 || b > 1024)
            return 2;
        burst = (unsigned)b;
    }
    events = calloc(count, sizeof(*events));
    if (!events)
        return 1;
    size_t js_size, pack_size;
    char *js = read_file(argv[1], &js_size), *pack = read_file(argv[2], &pack_size);
    uint64_t boot = cpu();
    check(pocket_runtime_boot(js, js_size, (uint8_t *)pack, pack_size, 480, 272));
    boot = cpu() - boot;
    snapshot("boot");
    if (!app)
    {
        check(pocket_runtime_harness_bind("benchDispatch"));
        check(pocket_runtime_harness_call(0, size, NULL));
        check(pocket_runtime_harness_call(4, seed, NULL));
    }
    for (int i = 0; i < 100; i++)
    {
        if (!app)
            check(pocket_runtime_harness_call(1, i, NULL));
#ifdef BENCH_NOTE
        PocketRuntimeInput warm_input = {.buttons = bench_note_frame(i, 1)};
        check(pocket_runtime_tick(&warm_input));
#else
        check(pocket_runtime_frame(0, 0, 0, 0));
#endif
        pocket_runtime_render();
    }
    snapshot("warm");
    for (int d = 0; d < 3; d++)
    {
        domains[d].peak = domains[d].live;
        domains[d].allocated = domains[d].allocations = domains[d].frees = 0;
    }
    peak = total;
    memset(stages, 0, sizeof(stages));
    stage_start = cpu();
    stage = 0;
    int masks[36000], mask_count = 0;
    const char *mask_path = getenv("BENCH_INPUT_MASKS");
    if (mask_path)
    {
        FILE *f = fopen(mask_path, "r");
        if (!f)
            return 1;
        while (mask_count < 36000 && fscanf(f, "%d", &masks[mask_count]) == 1)
            mask_count++;
        fclose(f);
        if (!mask_count)
            return 1;
    }
    ui_writes = 0;
    uint64_t start = wall(), startcpu = cpu(), render_cpu = 0;
    uint32_t hash = 2166136261u;
    int checksum = 0;
    pthread_t thread;
    origin = start + 10000000 + (uint64_t)(seed % 5) * 3333333;
    spacing = rate > 0 ? (uint64_t)(1e9 / rate) : 0;
    if (paced)
    {
        if (!spacing)
            return 2;
        pthread_create(&thread, NULL, producer, NULL);
    }
    int max_queue = 0;
    uint64_t frame_deadline = start + 10000000, missed = 0;
    int frame_count = 0;
    for (int i = 0; i < count;)
    {
        if (paced)
        {
            sleep_until(frame_deadline);
            frame_deadline += 16666667;
            if (wall() > frame_deadline)
                missed++;
        }
        int until = paced ? atomic_load_explicit(&available, memory_order_acquire) : i + 1;
        if (until - i > max_queue)
            max_queue = until - i;
        for (; i < until && i < count; i++)
        {
            current = &events[i];
            if (!paced)
                current->planned = current->ingress = timing ? wall() : 0;
            current->dispatch = timing ? wall() : 0;
            current->begin = current->dispatch;
            uint64_t c = timing ? cpu() : 0;
            pocket_bench_stage(2);
            if (!app)
                check(pocket_runtime_harness_call(1, 100 + i, &current->result));
            else
            {
                PocketRuntimeInput in = {.buttons = (mask_count ? masks[i % mask_count] : (i % 60 == 5 ? 8192 : 0))};
#ifdef BENCH_NOTE
                in.buttons = bench_note_frame(i, 0);
#endif
                check(pocket_runtime_tick(&in));
            }
            pocket_bench_stage(0);
            current->settled = timing ? wall() : 0;
            if (!current->end)
                current->end = current->settled;
            current->cpu = timing ? cpu() - c : 0;
            checksum = (checksum * 31u + (unsigned)current->result) & INT_MAX;
            if (trace == 2 && !app)
                check(pocket_runtime_harness_call(5, 0, &current->answer));
            current = NULL;
            if (BENCH_MEMORY && i % 100 == 99)
            {
                Retention *r = &retention[retention_count++];
                r->operation = i;
                r->total = total;
                for (int d = 0; d < 3; d++)
                    r->live[d] = domains[d].live;
            }
        }
        if (!app)
            check(pocket_runtime_frame(0, 0, 0, 0));
        uint64_t c = timing ? cpu() : 0;
        const uint8_t *pixels = pocket_runtime_render();
        render_cpu += timing ? cpu() - c : 0;
        frame_count++;
        if (trace == 2 && pixels)
            for (size_t b = 0; b < pocket_runtime_length(); b++)
            {
                hash ^= pixels[b];
                hash *= 16777619u;
            }
    }
    if (paced)
        pthread_join(thread, NULL);
    uint64_t elapsed = wall() - start, used = cpu() - startcpu;
    pocket_bench_stage(0);
    snapshot("active");
#ifdef BENCH_NOTE
    if (!bench_note_verify(count))
        return 1;
#endif
    int state = 0, answer = 0;
    if (!app)
    {
        check(pocket_runtime_harness_call(2, 0, &state));
        check(pocket_runtime_harness_call(5, 0, &answer));
    }
    printf("{\"record_kind\":\"oracle\",\"answer\":%d}\n", answer);
    if (!app)
        check(pocket_runtime_harness_call(3, 0, NULL));
    snapshot(app ? "disposal_unavailable" : "disposed");
    JS_RunGC(rt);
    snapshot("collected");
    struct rusage usage;
    getrusage(RUSAGE_SELF, &usage);
    struct timespec wall_resolution, cpu_resolution;
    clock_getres(CLOCK_MONOTONIC, &wall_resolution);
    clock_getres(CLOCK_THREAD_CPUTIME_ID, &cpu_resolution);
    uint64_t clock_start = wall();
    for (int j = 0; j < 10000; j++)
        wall();
    printf("{\"record_kind\":\"clock\",\"monotonic_resolution_ns\":%ld,\"thread_cpu_resolution_ns\":%ld,\"monotonic_"
           "read_average_ns\":%.2f}\n",
           wall_resolution.tv_nsec, cpu_resolution.tv_nsec, (double)(wall() - clock_start) / 10000);
    printf("{\"record_kind\":\"summary\",\"count\":%d,\"cpu_ns\":\"%llu\",\"wall_ns\":\"%llu\",\"boot_cpu_ns\":\"%"
           "llu\",\"render_cpu_ns\":\"%llu\",\"checksum\":%d,\"state\":%d,\"framebuffer_hash\":%u,\"ui_writes\":%llu,"
           "\"rss_high_water_kib\":%ld,\"trace_bytes\":%zu,\"max_queue\":%d,\"missed_deadlines\":%llu,\"frames\":%d,"
           "\"stage_cpu_ns\":[",
           count, (unsigned long long)used, (unsigned long long)elapsed, (unsigned long long)boot,
           (unsigned long long)render_cpu, checksum, state, hash, (unsigned long long)ui_writes, usage.ru_maxrss,
           count * sizeof(Event) + ((size_t)count / 100 + 1) * sizeof(Retention), max_queue, (unsigned long long)missed,
           frame_count);
    for (int k = 0; k < 5; k++)
        printf("%s\"%llu\"", k ? "," : "", (unsigned long long)stages[k]);
    puts("]}");
    for (int i = 0; i < count; i++)
    {
        Event *e = &events[i];
        printf("{\"record_kind\":\"transaction\",\"operation_id\":%d,\"planned\":\"%llu\",\"ingress\":\"%llu\","
               "\"dispatch\":\"%llu\",\"write_begin\":\"%llu\",\"write_end\":\"%llu\",\"memo_done\":\"%llu\","
               "\"observer_done\":\"%llu\",\"ui_write_done\":\"%llu\",\"batch_release\":\"%llu\",\"settled\":\"%llu\","
               "\"cpu_ns\":\"%llu\",\"result\":%d,\"answer\":%d}\n",
               i, (unsigned long long)e->planned, (unsigned long long)e->ingress, (unsigned long long)e->dispatch,
               (unsigned long long)e->begin, (unsigned long long)e->end, (unsigned long long)e->memo,
               (unsigned long long)e->observer, (unsigned long long)e->ui, (unsigned long long)e->release,
               (unsigned long long)e->settled, (unsigned long long)e->cpu, e->result, e->answer);
    }
    for (size_t r = 0; r < retention_count; r++)
        printf("{\"record_kind\":\"retention\",\"operation\":%d,\"total_live\":%zu,\"domains_live\":[%zu,%zu,%zu]}\n",
               retention[r].operation, retention[r].total, retention[r].live[0], retention[r].live[1],
               retention[r].live[2]);
    free(retention);
    pocket_runtime_shutdown();
    snapshot("shutdown");
    free(events);
    free(js);
    free(pack);
    if (domains[0].live || domains[1].live)
    {
        fprintf(stderr, "unreleased JS/graph bytes\n");
        return 1;
    }
    return 0;
}
