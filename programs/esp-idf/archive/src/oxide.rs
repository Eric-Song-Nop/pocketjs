//! C ABI for `pocket-guest-oxide` inside `pocket-idf-runtime`.

extern crate alloc;

use alloc::boxed::Box;
use alloc::ffi::CString;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::ffi::{c_char, c_int, c_void};
use core::ptr;
use core::slice;

use oxide_core::vm::native::HostFn;
use oxide_core::{ErrorKind, Throw, Value};
use pocket_drivers::abi::{PocketRuntime, POCKET_STATUS_FAILED, POCKET_STATUS_INVALID, POCKET_STATUS_OK};
use pocket_guest_oxide::{
    BindingProfile, BridgeValue, M5DeviceBridge, OxideGuest, OxideGuestConfig, engine_fingerprint,
    install_m5_namespace,
};
use pocket_runtime::abi::Handle;

unsafe extern "C" {
    fn pocket_host_log(level: c_int, message: *const c_char, length: usize);
}

fn idf_log(level: i32, bytes: &[u8]) {
    unsafe {
        pocket_host_log(level as c_int, bytes.as_ptr().cast::<c_char>(), bytes.len());
    }
}

#[repr(C)]
pub struct PocketOxideConfig {
    pub heap_limit: usize,
    pub min_heap: usize,
    pub gc_growth: f64,
    pub compact_frag_pct: u8,
    pub stack_limit: u32,
    pub native_stack_budget: usize,
    pub low_memory: bool,
    pub monotonic_ns: Option<extern "C" fn() -> u64>,
}

#[repr(C)]
#[derive(Default)]
pub struct PocketOxideStats {
    pub heap_reserved: usize,
    pub objects_live: usize,
    pub objects_used: usize,
    pub packed_live: usize,
    pub packed_used: usize,
    pub shapes_live: usize,
    pub shapes_used: usize,
    pub strings_live: usize,
    pub strings_used: usize,
    pub values_used_slots: usize,
    pub values_cap_slots: usize,
    pub code_units: usize,
    pub code_insns: usize,
    pub gc_collections: u64,
    pub gc_freed_bytes: u64,
    pub gc_live_bytes: usize,
    pub gc_time_ns: u64,
    pub drop_reg_calls: u64,
    pub eager_drops_object: u64,
    pub eager_drops_packed: u64,
    pub reuse_object_hits: u64,
    pub reuse_object_misses: u64,
    pub reuse_spread_hits: u64,
    pub reuse_spread_misses: u64,
    pub packed_allocs: u64,
    pub reuse_packed_hits: u64,
    pub reuse_packed_misses: u64,
    pub packed_inflations: u64,
    pub boot_us: u64,
}

#[repr(C)]
#[derive(Default)]
pub struct PocketOxidePuiStats {
    pub active_frames: u64,
    pub idle_frames_skipped: u64,
    pub manual_gc_runs: u64,
    pub step_recoveries: u64,
    pub view_errors: u64,
    pub last_tick: u64,
    pub next_wake: i64,
    pub pui_mounted: bool,
}

#[repr(C)]
pub struct PocketOxideBridgeValue {
    pub kind: u32, // 0 = number, 1 = text, 2 = array
    pub name: *const u8,
    pub name_len: usize,
    pub number: f64,
    pub text: *const u8,
    pub text_len: usize,
    pub array: *const f64,
    pub array_len: usize,
}

#[repr(C)]
pub struct PocketOxideM5Bridge {
    pub ctx: *mut c_void,
    pub next_value: Option<unsafe extern "C" fn(*mut c_void, *mut PocketOxideBridgeValue) -> bool>,
    pub next_event: Option<unsafe extern "C" fn(*mut c_void, *mut PocketOxideBridgeValue) -> bool>,
    pub dispatch_request: Option<unsafe extern "C" fn(*mut c_void, *const u8, usize) -> bool>,
    pub next_texture:
        Option<unsafe extern "C" fn(*mut c_void, *mut *const u8, *mut usize, *mut i32) -> bool>,
}

pub struct PocketOxideGuest {
    guest: OxideGuest,
    error_cstr: CString,
}

static mut MONOTONIC_CB: Option<extern "C" fn() -> u64> = None;

fn monotonic_trampoline() -> u64 {
    unsafe {
        match MONOTONIC_CB {
            Some(f) => f(),
            None => 0,
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn pocket_oxide_guest_create(
    config: *const PocketOxideConfig,
) -> *mut PocketOxideGuest {
    let cfg = if let Some(c) = unsafe { config.as_ref() } {
        let monotonic_ns = if c.monotonic_ns.is_some() {
            unsafe {
                MONOTONIC_CB = c.monotonic_ns;
            }
            Some(monotonic_trampoline as fn() -> u64)
        } else {
            None
        };
        OxideGuestConfig {
            profile: BindingProfile::Idf,
            heap_limit: c.heap_limit,
            min_heap: c.min_heap,
            gc_growth: c.gc_growth,
            compact_frag_pct: c.compact_frag_pct,
            stack_limit: c.stack_limit,
            native_stack_budget: c.native_stack_budget,
            low_memory: c.low_memory,
            manual_gc: true,
            dev_atomic_mode: false,
            monotonic_ns,
            log_fn: Some(idf_log),
        }
    } else {
        OxideGuestConfig {
            log_fn: Some(idf_log),
            ..OxideGuestConfig::default()
        }
    };
    let handle = Box::new(PocketOxideGuest {
        guest: OxideGuest::new(cfg),
        error_cstr: CString::default(),
    });
    Box::into_raw(handle)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn pocket_runtime_set_oxide_guest(
    runtime: *mut PocketRuntime,
    guest: *mut PocketOxideGuest,
) -> i32 {
    let Some(rt_handle) = (unsafe { Handle::from_raw(runtime) }) else {
        return POCKET_STATUS_INVALID;
    };
    let Some(g) = (unsafe { guest.as_ref() }) else {
        return POCKET_STATUS_INVALID;
    };
    let boxed = Box::new(g.guest.clone());
    match rt_handle.with_runtime(|rt| {
        rt.set_guest(boxed)?;
        Ok(())
    }) {
        Ok(()) => POCKET_STATUS_OK,
        Err(_) => POCKET_STATUS_FAILED,
    }
}

fn call_bridge_value(
    cx: &mut oxide_core::NativeCx<'_>,
    cb: Value,
    val: &PocketOxideBridgeValue,
    scratch_arr: &core::cell::Cell<Option<(oxide_core::Handle, usize)>>,
) -> Result<(), Throw> {
    cx.scope(|s| {
        let cb_root = s.root(cb);
        let name_bytes = if val.name.is_null() || val.name_len == 0 {
            &[][..]
        } else {
            unsafe { slice::from_raw_parts(val.name, val.name_len) }
        };
        let sid = if name_bytes.is_ascii() {
            s.cx().heap_mut().intern_latin1(name_bytes)
        } else {
            let name_str = core::str::from_utf8(name_bytes).unwrap_or("");
            s.cx().heap_mut().intern(name_str)
        }
        .map_err(|_| {
            Throw(Value::object(
                s.cx().intrinsic(oxide_core::Intrinsic::OutOfMemoryError),
            ))
        })?;
        let arg0 = s.root(Value::string(sid));

        let arg1_raw = match val.kind {
            1 => {
                let text_bytes = if val.text.is_null() || val.text_len == 0 {
                    &[][..]
                } else {
                    unsafe { slice::from_raw_parts(val.text, val.text_len) }
                };
                let txt = core::str::from_utf8(text_bytes).unwrap_or("");
                s.cx().new_string(txt).map_err(|_| {
                    Throw(Value::object(
                        s.cx().intrinsic(oxide_core::Intrinsic::OutOfMemoryError),
                    ))
                })?
            }
            2 => {
                let slice_f = if val.array.is_null() || val.array_len == 0 {
                    &[][..]
                } else {
                    unsafe { slice::from_raw_parts(val.array, val.array_len) }
                };
                if s.cx().has_linear_state() {
                    if let Some((h, prev_len)) = scratch_arr.get() {
                        let arr_val = s.cx().held(h);
                        if let Some(arr_obj) = arr_val.as_object() {
                            if slice_f.len() < prev_len {
                                let len_key = s.cx().key_latin1(b"length").map_err(|_| {
                                    Throw(Value::object(
                                        s.cx().intrinsic(oxide_core::Intrinsic::OutOfMemoryError),
                                    ))
                                })?;
                                s.cx().set(
                                    arr_obj,
                                    len_key,
                                    Value::int32(slice_f.len() as i32),
                                    arr_val,
                                )?;
                            }
                            for (i, &x) in slice_f.iter().enumerate() {
                                if let Some(idx_key) = oxide_core::PropertyKey::index(i as u32) {
                                    s.cx().set(
                                        arr_obj,
                                        idx_key,
                                        Value::number(x),
                                        arr_val,
                                    )?;
                                }
                            }
                            if slice_f.len() != prev_len {
                                scratch_arr.set(Some((h, slice_f.len())));
                            }
                            arr_val
                        } else {
                            let vals: Vec<Value> =
                                slice_f.iter().map(|&x| Value::number(x)).collect();
                            let arr = s.cx().new_array_from(&vals)?;
                            Value::object(arr)
                        }
                    } else {
                        let vals: Vec<Value> = slice_f.iter().map(|&x| Value::number(x)).collect();
                        let arr = s.cx().new_array_from(&vals)?;
                        let arr_val = Value::object(arr);
                        let h = s.cx().hold(arr_val);
                        scratch_arr.set(Some((h, slice_f.len())));
                        arr_val
                    }
                } else {
                    let vals: Vec<Value> = slice_f.iter().map(|&x| Value::number(x)).collect();
                    let arr = s.cx().new_array_from(&vals)?;
                    Value::object(arr)
                }
            }
            _ => Value::number(val.number),
        };
        let arg1 = s.root(arg1_raw);
        let _ = s.cx().call(*cb_root, Value::UNDEFINED, &[*arg0, *arg1])?;
        Ok(())
    })
}

struct CBridgeAdapter {
    ctx: *mut c_void,
    next_value: Option<unsafe extern "C" fn(*mut c_void, *mut PocketOxideBridgeValue) -> bool>,
    dispatch_request: Option<unsafe extern "C" fn(*mut c_void, *const u8, usize) -> bool>,
}

impl M5DeviceBridge for CBridgeAdapter {
    fn poll_values(&mut self, sink: &mut dyn FnMut(BridgeValue<'_>)) {
        let Some(nv) = self.next_value else {
            return;
        };
        let mut v = PocketOxideBridgeValue {
            kind: 0,
            name: ptr::null(),
            name_len: 0,
            number: 0.0,
            text: ptr::null(),
            text_len: 0,
            array: ptr::null(),
            array_len: 0,
        };
        while unsafe { nv(self.ctx, &mut v) } {
            let name_bytes = if v.name.is_null() || v.name_len == 0 {
                &[][..]
            } else {
                unsafe { slice::from_raw_parts(v.name, v.name_len) }
            };
            let Ok(name) = core::str::from_utf8(name_bytes) else {
                continue;
            };
            match v.kind {
                1 => {
                    let tb = if v.text.is_null() || v.text_len == 0 {
                        &[][..]
                    } else {
                        unsafe { slice::from_raw_parts(v.text, v.text_len) }
                    };
                    if let Ok(text) = core::str::from_utf8(tb) {
                        sink(BridgeValue::Text { name, text });
                    }
                }
                2 => {
                    let arr = if v.array.is_null() || v.array_len == 0 {
                        &[][..]
                    } else {
                        unsafe { slice::from_raw_parts(v.array, v.array_len) }
                    };
                    sink(BridgeValue::Array { name, values: arr });
                }
                _ => sink(BridgeValue::Number {
                    name,
                    value: v.number,
                }),
            }
        }
    }

    fn dispatch_request(&mut self, req: &str) -> bool {
        if let Some(dr) = self.dispatch_request {
            unsafe { dr(self.ctx, req.as_ptr(), req.len()) }
        } else {
            false
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn pocket_oxide_guest_install_m5(
    guest: *mut PocketOxideGuest,
    bridge: *const PocketOxideM5Bridge,
) -> i32 {
    let Some(g) = (unsafe { guest.as_ref() }) else {
        return POCKET_STATUS_INVALID;
    };
    let Some(b) = (unsafe { bridge.as_ref() }) else {
        return POCKET_STATUS_INVALID;
    };
    let ctx_ptr = b.ctx;
    let next_value = b.next_value;
    let next_event = b.next_event;
    let dispatch_request = b.dispatch_request;
    let next_texture = b.next_texture;

    // Attach typed Protocol v1 hardware port bridge (`ui.__pui_ports`).
    g.guest.set_m5_bridge(Box::new(CBridgeAdapter {
        ctx: ctx_ptr,
        next_value,
        dispatch_request,
    }));

    let scratch_arr: Rc<core::cell::Cell<Option<(oxide_core::Handle, usize)>>> =
        Rc::new(core::cell::Cell::new(None));
    let sync_fn: Rc<HostFn> = Rc::new(move |cx, call| {
        let cb_num = call.arg(cx, 0);
        let cb_txt = call.arg(cx, 1);
        let cb_arr = call.arg(cx, 2);
        let cb_evt = call.arg(cx, 3);
        let mut calls = 0i32;
        if let Some(nv) = next_value {
            let mut v = PocketOxideBridgeValue {
                kind: 0,
                name: ptr::null(),
                name_len: 0,
                number: 0.0,
                text: ptr::null(),
                text_len: 0,
                array: ptr::null(),
                array_len: 0,
            };
            while unsafe { nv(ctx_ptr, &mut v) } {
                let cb = match v.kind {
                    1 => cb_txt,
                    2 => cb_arr,
                    _ => cb_num,
                };
                if !cx.is_callable(cb) {
                    continue;
                }
                call_bridge_value(cx, cb, &v, &scratch_arr)?;
                calls += 1;
            }
        }
        if let Some(ne) = next_event {
            let mut v = PocketOxideBridgeValue {
                kind: 0,
                name: ptr::null(),
                name_len: 0,
                number: 0.0,
                text: ptr::null(),
                text_len: 0,
                array: ptr::null(),
                array_len: 0,
            };
            while unsafe { ne(ctx_ptr, &mut v) } {
                if !cx.is_callable(cb_evt) {
                    continue;
                }
                call_bridge_value(cx, cb_evt, &v, &scratch_arr)?;
                calls += 1;
            }
        }
        Ok(Value::int32(calls))
    });

    let request_fn: Rc<HostFn> = Rc::new(move |cx, call| {
        let arg = call.arg(cx, 0);
        let Some(text) = cx.string_lossy(arg) else {
            return Err(Throw(
                cx.new_error(ErrorKind::Type, "m5.request expects a string")
                    .unwrap_or(Value::UNDEFINED),
            ));
        };
        let ok = if let Some(dr) = dispatch_request {
            unsafe { dr(ctx_ptr, text.as_ptr(), text.len()) }
        } else {
            false
        };
        Ok(Value::bool(ok))
    });

    let textures_fn: Rc<HostFn> = Rc::new(move |cx, call| {
        let cb = call.arg(cx, 0);
        if !cx.is_callable(cb) {
            return Err(Throw(
                cx.new_error(ErrorKind::Type, "m5.textures expects a function")
                    .unwrap_or(Value::UNDEFINED),
            ));
        }
        let mut calls = 0i32;
        if let Some(nt) = next_texture {
            let mut name_ptr: *const u8 = ptr::null();
            let mut name_len: usize = 0;
            let mut handle: i32 = -1;
            while unsafe { nt(ctx_ptr, &mut name_ptr, &mut name_len, &mut handle) } {
                let bytes = if name_ptr.is_null() || name_len == 0 {
                    &[][..]
                } else {
                    unsafe { slice::from_raw_parts(name_ptr, name_len) }
                };
                let name = core::str::from_utf8(bytes).unwrap_or("");
                let mark = cx.heap_mut().roots().mark();
                cx.heap_mut().roots().push(cb);
                let r = (|| -> Result<(), Throw> {
                    let arg0 = cx.new_string(name).map_err(|_| {
                        Throw(Value::object(
                            cx.intrinsic(oxide_core::Intrinsic::OutOfMemoryError),
                        ))
                    })?;
                    cx.heap_mut().roots().push(arg0);
                    let _ = cx.call(cb, Value::UNDEFINED, &[arg0, Value::int32(handle)])?;
                    Ok(())
                })();
                cx.heap_mut().roots().truncate(mark);
                r?;
                calls += 1;
            }
        }
        Ok(Value::int32(calls))
    });

    match install_m5_namespace(&g.guest, sync_fn, request_fn, textures_fn) {
        Ok(()) => POCKET_STATUS_OK,
        Err(_) => POCKET_STATUS_FAILED,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn pocket_oxide_guest_stats(
    guest: *const PocketOxideGuest,
    out: *mut PocketOxideStats,
) -> bool {
    let Some(g) = (unsafe { guest.as_ref() }) else {
        return false;
    };
    let Some(dst) = (unsafe { out.as_mut() }) else {
        return false;
    };
    let inner = g.guest.inner.borrow();
    let Some(rep) = inner.memory_report() else {
        return false;
    };
    let ps = inner.perceus_stats();
    *dst = PocketOxideStats {
        heap_reserved: rep.reserved_bytes(),
        objects_live: rep.objects.live,
        objects_used: rep.objects.used_bytes,
        packed_live: rep.packed.live,
        packed_used: rep.packed.used_bytes,
        shapes_live: rep.shapes.live,
        shapes_used: rep.shapes.used_bytes,
        strings_live: rep.strings.live,
        strings_used: rep.strings.used_bytes,
        values_used_slots: rep.values.used_slots,
        values_cap_slots: rep.values.capacity_slots,
        code_units: rep.code.units,
        code_insns: rep.code.instructions,
        gc_collections: rep.gc.collections as u64,
        gc_freed_bytes: rep.gc.freed_bytes as u64,
        gc_live_bytes: rep.gc.live_bytes,
        gc_time_ns: rep.gc.total_pause.as_nanos() as u64,
        drop_reg_calls: ps.drop_reg_calls,
        eager_drops_object: ps.eager_drops_object,
        eager_drops_packed: ps.eager_drops_packed,
        reuse_object_hits: ps.reuse_object_hits,
        reuse_object_misses: ps.reuse_object_misses,
        reuse_spread_hits: ps.reuse_spread_hits,
        reuse_spread_misses: ps.reuse_spread_misses,
        packed_allocs: ps.packed_allocs,
        reuse_packed_hits: ps.reuse_packed_hits,
        reuse_packed_misses: ps.reuse_packed_misses,
        packed_inflations: ps.packed_inflations,
        boot_us: inner.boot_us,
    };
    true
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn pocket_oxide_guest_error(
    guest: *mut PocketOxideGuest,
) -> *const c_char {
    let Some(g) = (unsafe { guest.as_mut() }) else {
        return c"invalid oxide guest".as_ptr();
    };
    let msg = g
        .guest
        .inner
        .borrow()
        .last_error()
        .unwrap_or("ok")
        .as_bytes()
        .to_vec();
    let sanitized: Vec<u8> = msg.into_iter().map(|b| if b == 0 { b'?' } else { b }).collect();
    g.error_cstr = CString::new(sanitized).unwrap_or_default();
    g.error_cstr.as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn pocket_oxide_guest_pui_stats(
    guest: *const PocketOxideGuest,
    out: *mut PocketOxidePuiStats,
) -> bool {
    let Some(g) = (unsafe { guest.as_ref() }) else {
        return false;
    };
    let Some(dst) = (unsafe { out.as_mut() }) else {
        return false;
    };
    let inner = g.guest.inner.borrow();
    let c = inner.pui_counters();
    *dst = PocketOxidePuiStats {
        active_frames: c.active_frames,
        idle_frames_skipped: c.idle_frames_skipped,
        manual_gc_runs: c.manual_gc_runs,
        step_recoveries: c.step_recoveries,
        view_errors: c.view_errors,
        last_tick: c.last_tick,
        next_wake: c.next_wake,
        pui_mounted: inner.is_pui_mounted(),
    };
    true
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn pocket_oxide_engine_fingerprint(out_32: *mut u8) -> bool {
    if out_32.is_null() {
        return false;
    }
    let fp = engine_fingerprint();
    unsafe {
        ptr::copy_nonoverlapping(fp.as_ptr(), out_32, 32);
    }
    true
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn pocket_oxide_guest_eval_oxbc(
    guest: *mut PocketOxideGuest,
    bytes: *const u8,
    len: usize,
) -> i32 {
    let Some(g) = (unsafe { guest.as_ref() }) else {
        return POCKET_STATUS_INVALID;
    };
    if bytes.is_null() || len == 0 {
        return POCKET_STATUS_INVALID;
    }
    let slice = unsafe { slice::from_raw_parts(bytes, len) };
    match g.guest.eval_oxbc_module(slice) {
        Ok(()) => POCKET_STATUS_OK,
        Err(_) => POCKET_STATUS_FAILED,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn pocket_oxide_guest_destroy(guest: *mut PocketOxideGuest) {
    if !guest.is_null() {
        unsafe {
            drop(Box::from_raw(guest));
        }
    }
}
