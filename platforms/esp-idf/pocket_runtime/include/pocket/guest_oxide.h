#pragma once
#include "pocket_runtime.h"
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct pocket_oxide_guest pocket_oxide_guest;

typedef struct {
  size_t heap_limit;
  size_t min_heap;
  double gc_growth;
  uint8_t compact_frag_pct;
  uint32_t stack_limit;
  size_t native_stack_budget;
  bool low_memory;
  uint64_t (*monotonic_ns)(void);
} pocket_oxide_config;

typedef struct {
  size_t heap_reserved;
  size_t objects_live;
  size_t objects_used;
  size_t packed_live;
  size_t packed_used;
  size_t shapes_live;
  size_t shapes_used;
  size_t strings_live;
  size_t strings_used;
  size_t values_used_slots;
  size_t values_cap_slots;
  size_t code_units;
  size_t code_insns;
  uint64_t gc_collections;
  uint64_t gc_freed_bytes;
  size_t gc_live_bytes;
  uint64_t gc_time_ns;
  uint64_t drop_reg_calls;
  uint64_t eager_drops_object;
  uint64_t eager_drops_packed;
  uint64_t reuse_object_hits;
  uint64_t reuse_object_misses;
  uint64_t reuse_spread_hits;
  uint64_t reuse_spread_misses;
  uint64_t packed_allocs;
  uint64_t reuse_packed_hits;
  uint64_t reuse_packed_misses;
  uint64_t packed_inflations;
  uint64_t boot_us;
} pocket_oxide_stats;

typedef struct {
  uint64_t active_frames;
  uint64_t idle_frames_skipped;
  uint64_t manual_gc_runs;
  uint64_t step_recoveries;
  uint64_t view_errors;
  uint64_t last_tick;
  int64_t next_wake;
  bool pui_mounted;
} pocket_oxide_pui_stats;

typedef struct {
  uint32_t kind; /* 0 = number, 1 = text, 2 = array */
  const uint8_t *name;
  size_t name_len;
  double number;
  const uint8_t *text;
  size_t text_len;
  const double *array;
  size_t array_len;
} pocket_oxide_bridge_value;

typedef struct {
  void *ctx;
  bool (*next_value)(void *ctx, pocket_oxide_bridge_value *out);
  bool (*next_event)(void *ctx, pocket_oxide_bridge_value *out);
  bool (*dispatch_request)(void *ctx, const uint8_t *text, size_t len);
  bool (*next_texture)(void *ctx, const uint8_t **name, size_t *name_len,
                       int32_t *handle);
} pocket_oxide_m5_bridge;

pocket_oxide_guest *pocket_oxide_guest_create(const pocket_oxide_config *config);
int32_t pocket_runtime_set_oxide_guest(pocket_runtime *runtime,
                                       pocket_oxide_guest *guest);
int32_t pocket_oxide_guest_install_m5(pocket_oxide_guest *guest,
                                      const pocket_oxide_m5_bridge *bridge);
bool pocket_oxide_guest_stats(const pocket_oxide_guest *guest,
                              pocket_oxide_stats *out);
bool pocket_oxide_guest_pui_stats(const pocket_oxide_guest *guest,
                                  pocket_oxide_pui_stats *out);
bool pocket_oxide_engine_fingerprint(uint8_t out_32[32]);
int32_t pocket_oxide_guest_eval_oxbc(pocket_oxide_guest *guest,
                                     const uint8_t *bytes, size_t len);
const char *pocket_oxide_guest_error(pocket_oxide_guest *guest);
void pocket_oxide_guest_destroy(pocket_oxide_guest *guest);

#ifdef __cplusplus
}
#endif
