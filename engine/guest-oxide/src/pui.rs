//! Perceus-UI Linear Application Protocol (version 1) driver, non-retaining
//! command-buffer flush, layout bounds query, and manual idle/page-change GC
//! for `pocket-guest-oxide` (`docs/perceus-ui/implementation.md` §7–§8).

use alloc::{format, rc::Rc, string::String, vec::Vec};
use core::cell::RefCell;

use oxide_core::heap::buffer::ElementKind;
use oxide_core::ui_host::{
    CMD_CREATE_NODE, CMD_CREATE_NODE_WITH_ID, CMD_DESTROY_NODE, CMD_INSERT_BEFORE, CMD_NOP,
    CMD_REMOVE_CHILD, CMD_SET_ACTIVE, CMD_SET_FOCUS, CMD_SET_IMAGE, CMD_SET_NODE_BOUNDS,
    CMD_SET_PROP_BITS, CMD_SET_PROP_INT, CMD_SET_STYLE, CMD_SET_TEXT_UTF8, PRE_FLAG_CHECKPOINT,
    PRE_FLAG_STEP, PRE_FLAG_VIEW, PROTOCOL_VERSION,
};
use oxide_core::vm::native::HostFn;
use oxide_core::{
    ErrorKind, Handle, HeapError, NativeCx, ObjectId, PropertyDescriptor, PropertyKey, Runtime,
    Throw, Value,
};
use pocket_runtime::{GuestFrame, OpArg, OpContext, OpResult};

use crate::ports::{M5PortState, deliver_active_streams};

/// Maximum touch contact arity served from pre-allocated cached JS arrays
/// (zero per-frame JS allocation during multi-touch drags).
const MAX_CACHED_TOUCH_ARITY: usize = 8;

/// Threshold of `destroyNode` operations in a single frame that signals a
/// page/screen transition for automatic manual GC (`implementation.md` §8.2 & §10).
pub const PAGE_CHANGE_DESTROY_THRESHOLD: u32 = 4;

/// Shared slot mutated by `ui.__pui_mount`, `ui.__pui_notifyPageChange`, and
/// `destroyNode` counters during execution.
#[derive(Default)]
pub struct PuiMountSlot {
    pub mount_count: u32,
    pub app_handle: Option<Handle>,
    pub destroy_burst_count: u32,
    pub page_change_gc_pending: bool,
}

/// Runtime telemetry for Protocol v1 frame execution.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PuiFrameCounters {
    pub active_frames: u64,
    pub idle_frames_skipped: u64,
    pub manual_gc_runs: u64,
    pub step_recoveries: u64,
    pub view_errors: u64,
    pub last_tick: u64,
    pub next_wake: i64,
}

/// Mounted Protocol v1 application state held by `OxideGuestInner`.
pub struct PuiAppState {
    pub schema: String,
    pub app_handle: Handle,
    pub fn_init: Handle,
    pub fn_pre: Handle,
    pub fn_step: Handle,
    pub fn_view: Handle,
    pub fn_post: Handle,
    pub fn_checkpoint: Option<Handle>,
    pub fn_recover: Option<Handle>,
    pub fn_deliver: Option<Handle>,
    pub fn_encode: Option<Handle>,
    pub fn_decode: Option<Handle>,
    pub fn_migrate: Option<Handle>,
    pub tick: u64,
    pub next_wake: i64,
    pub last_buttons: u32,
    pub had_touches_last_frame: bool,
    pub gc_dirty: bool,
    pub cached_touch_arrays: [Option<(Handle, Handle)>; MAX_CACHED_TOUCH_ARITY],
    pub counters: PuiFrameCounters,
}

impl PuiAppState {
    pub fn release_handles(&mut self, rt: &mut Runtime) {
        rt.release(self.app_handle);
        rt.release(self.fn_init);
        rt.release(self.fn_pre);
        rt.release(self.fn_step);
        rt.release(self.fn_view);
        rt.release(self.fn_post);
        if let Some(h) = self.fn_checkpoint.take() {
            rt.release(h);
        }
        if let Some(h) = self.fn_recover.take() {
            rt.release(h);
        }
        if let Some(h) = self.fn_deliver.take() {
            rt.release(h);
        }
        if let Some(h) = self.fn_encode.take() {
            rt.release(h);
        }
        if let Some(h) = self.fn_decode.take() {
            rt.release(h);
        }
        if let Some(h) = self.fn_migrate.take() {
            rt.release(h);
        }
        for pair in self.cached_touch_arrays.iter_mut() {
            if let Some((t_h, h_h)) = pair.take() {
                rt.release(t_h);
                rt.release(h_h);
            }
        }
    }
}

#[inline]
fn u32_val(v: u32) -> Value {
    if v <= i32::MAX as u32 {
        Value::int32(v as i32)
    } else {
        Value::number(v as f64)
    }
}

fn define_data(
    cx: &mut NativeCx<'_>,
    object: ObjectId,
    name: &str,
    value: Value,
) -> Result<(), Throw> {
    let desc = PropertyDescriptor {
        value: Some(value),
        writable: Some(true),
        enumerable: Some(true),
        configurable: Some(true),
        ..PropertyDescriptor::default()
    };
    cx.define_own_str(object, name, &desc)?;
    Ok(())
}

fn throw_err(cx: &mut NativeCx<'_>, kind: ErrorKind, msg: &str) -> Throw {
    match cx.new_error(kind, msg) {
        Ok(val) => Throw(val),
        Err(_) => Throw(Value::object(
            cx.intrinsic(oxide_core::Intrinsic::OutOfMemoryError),
        )),
    }
}

fn heap_throw(cx: &mut NativeCx<'_>, _err: HeapError) -> Throw {
    Throw(Value::object(
        cx.intrinsic(oxide_core::Intrinsic::OutOfMemoryError),
    ))
}

fn format_throw(rt: &mut Runtime, thrown: Throw) -> String {
    let val = thrown.0;
    if let Some(summary) = rt.thrown_summary(val) {
        let name = summary.name.as_deref().unwrap_or("Error");
        let text = summary.message.as_deref().unwrap_or("");
        match summary.stack.as_deref() {
            Some(st) if !st.is_empty() => format!("{name}: {text}\n{st}"),
            _ => format!("{name}: {text}"),
        }
    } else {
        rt.scope(|s| {
            let rooted = s.root(val);
            s.cx()
                .to_string(*rooted)
                .ok()
                .and_then(|st| s.cx().string_lossy(st))
        })
        .unwrap_or_else(|| String::from("JS exception"))
    }
}

fn value_to_wake_i64(cx: &mut NativeCx<'_>, val: Value) -> Result<i64, Throw> {
    if val.is_undefined() || val.is_null() {
        return Ok(-1);
    }
    if let Some(i) = val.as_int32() {
        return Ok(i64::from(i));
    }
    let n = cx.to_number(val)?;
    if !n.is_finite() || n < 0.0 {
        Ok(-1)
    } else {
        Ok(n as i64)
    }
}

fn value_to_u32_flags(rt: &mut Runtime, val: Value) -> Result<u32, Throw> {
    if let Some(i) = val.as_int32() {
        return Ok(i as u32);
    }
    if val.is_undefined() || val.is_null() {
        return Ok(0);
    }
    let n = rt.native_cx().to_number(val)?;
    if !n.is_finite() {
        Ok(0)
    } else {
        Ok(n as i64 as u32)
    }
}

fn extract_required_method(
    scope: &mut oxide_core::RootScope<'_, '_, '_>,
    app_obj: ObjectId,
    name: &'static str,
) -> Result<Handle, String> {
    let val = scope
        .get_str(app_obj, name)
        .map_err(|_| format!("failed reading Protocol v1 method `app.{name}`"))?;
    if !scope.cx().is_callable(*val) {
        return Err(format!("missing required Protocol v1 method `app.{name}`"));
    }
    Ok(scope.hold(*val))
}

fn extract_optional_method(
    scope: &mut oxide_core::RootScope<'_, '_, '_>,
    app_obj: ObjectId,
    name: &'static str,
) -> Result<Option<Handle>, String> {
    let val = scope
        .get_str(app_obj, name)
        .map_err(|_| format!("failed reading optional Protocol v1 method `app.{name}`"))?;
    if val.is_undefined() || val.is_null() {
        return Ok(None);
    }
    if !scope.cx().is_callable(*val) {
        return Err(format!("Protocol v1 member `app.{name}` is not callable"));
    }
    Ok(Some(scope.hold(*val)))
}

/// Install Protocol v1 helpers onto `ui`:
/// - `ui.__pui_mount(app)`
/// - `ui.__pui_notifyPageChange()`
/// - `ui.__buttons` (canonical PocketJS + StopWatch button bitmasks)
/// - `ui.flushCommands(int32Array, wordCount)` (non-retaining leaf)
/// - `ui.getNodeBounds(id, outInt32Array?)` (non-retaining leaf via PocketJS `layoutOf` op 63)
pub fn mount_pui_helpers(
    cx: &mut NativeCx<'_>,
    ui_obj: ObjectId,
    ops: OpContext,
    slot: Rc<RefCell<PuiMountSlot>>,
) -> Result<(), Throw> {
    cx.scope(|s| {
        // 1. ui.__buttons (matches packages/perceus-ui/src/kernel/node_tree.ts 1:1)
        let buttons = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;
        let btn_entries: [(&str, i32); 20] = [
            ("SELECT", 0x0001),
            ("START", 0x0008),
            ("UP", 0x0010),
            ("RIGHT", 0x0020),
            ("DOWN", 0x0040),
            ("LEFT", 0x0080),
            ("LTRIGGER", 0x0100),
            ("RTRIGGER", 0x0200),
            ("A", 0x0100),
            ("KEYA", 0x0100),
            ("L", 0x0100),
            ("B", 0x0200),
            ("KEYB", 0x0200),
            ("R", 0x0200),
            ("ZL", 0x0400),
            ("ZR", 0x0800),
            ("TRIANGLE", 0x1000),
            ("CIRCLE", 0x2000),
            ("CROSS", 0x4000),
            ("SQUARE", 0x8000),
        ];
        for (name, mask) in btn_entries {
            define_data(s.cx(), *buttons, name, Value::int32(mask))?;
        }
        define_data(s.cx(), ui_obj, "__buttons", buttons.into())?;

        // 2. ui.__pui_mount(app)
        let mount_slot = Rc::clone(&slot);
        let mount_fn: Rc<HostFn> = Rc::new(move |cx, call| {
            let app_val = call.arg(cx, 0);
            if !app_val.is_any_object() {
                return Err(throw_err(
                    cx,
                    ErrorKind::Type,
                    "ui.__pui_mount expects an application object",
                ));
            }
            let already = {
                let mut st = mount_slot.borrow_mut();
                st.mount_count += 1;
                st.mount_count > 1
            };
            if already {
                return Err(throw_err(
                    cx,
                    ErrorKind::Type,
                    "ui.__pui_mount must be called exactly once",
                ));
            }
            let h = cx.hold(app_val);
            mount_slot.borrow_mut().app_handle = Some(h);
            Ok(Value::UNDEFINED)
        });
        let f_mount = s
            .cx()
            .new_host_function("__pui_mount", 1, false, &[], mount_fn)
            .map_err(|e| heap_throw(s.cx(), e))?;
        define_data(s.cx(), ui_obj, "__pui_mount", Value::object(f_mount))?;

        // 3. ui.__pui_notifyPageChange() (non-retaining leaf hint for manual GC)
        let page_slot = Rc::clone(&slot);
        let page_fn: Rc<HostFn> = Rc::new(move |_cx, _call| {
            page_slot.borrow_mut().page_change_gc_pending = true;
            Ok(Value::UNDEFINED)
        });
        let f_page = s
            .cx()
            .new_host_function_non_retaining("__pui_notifyPageChange", 0, &[], page_fn)
            .map_err(|e| heap_throw(s.cx(), e))?;
        define_data(
            s.cx(),
            ui_obj,
            "__pui_notifyPageChange",
            Value::object(f_page),
        )?;

        // 4. ui.flushCommands(int32Array, wordCount) (non-retaining leaf, §7.3)
        let flush_ops = ops.clone();
        let flush_slot = Rc::clone(&slot);
        let flush_fn: Rc<HostFn> = Rc::new(move |cx, call| {
            let buf_arg = call.arg(cx, 0);
            let Some(obj) = buf_arg.as_object() else {
                return Err(throw_err(
                    cx,
                    ErrorKind::Type,
                    "flushCommands expects an Int32Array",
                ));
            };
            let explicit_words = if call.argc() >= 2 && !call.arg(cx, 1).is_undefined() {
                let n = call
                    .arg(cx, 1)
                    .as_int32()
                    .unwrap_or_else(|| cx.to_number(call.arg(cx, 1)).unwrap_or(0.0) as i32);
                if n < 0 {
                    return Err(throw_err(
                        cx,
                        ErrorKind::Range,
                        "flushCommands word count must be >= 0",
                    ));
                }
                Some(n as usize)
            } else {
                None
            };
            let Some((ElementKind::Int32, buf_id, byte_offset, Some(elem_len))) =
                cx.typed_array_view(obj)
            else {
                return Err(throw_err(
                    cx,
                    ErrorKind::Type,
                    "flushCommands expects an attached Int32Array",
                ));
            };
            let word_len = match explicit_words {
                Some(n) if n <= elem_len => n,
                Some(_) => {
                    return Err(throw_err(
                        cx,
                        ErrorKind::Range,
                        "flushCommands word count exceeds Int32Array length",
                    ));
                }
                None => elem_len,
            };
            let Some(raw_bytes) = cx.array_buffer_bytes(buf_id) else {
                return Err(throw_err(
                    cx,
                    ErrorKind::Type,
                    "flushCommands Int32Array buffer is detached",
                ));
            };
            let byte_end = byte_offset.saturating_add(word_len.saturating_mul(4));
            let Some(slice) = raw_bytes.get(byte_offset..byte_end) else {
                return Err(throw_err(
                    cx,
                    ErrorKind::Range,
                    "flushCommands view out of bounds",
                ));
            };
            let (dispatched, destroys) =
                flush_command_bytes_to_ops(&flush_ops, slice).map_err(|msg| {
                    throw_err(cx, ErrorKind::Range, msg)
                })?;
            if destroys > 0 {
                let mut st = flush_slot.borrow_mut();
                st.destroy_burst_count = st.destroy_burst_count.saturating_add(destroys);
            }
            Ok(u32_val(dispatched))
        });
        let f_flush = s
            .cx()
            .new_host_function_non_retaining("flushCommands", 2, &[], flush_fn)
            .map_err(|e| heap_throw(s.cx(), e))?;
        define_data(s.cx(), ui_obj, "flushCommands", Value::object(f_flush))?;

        // 5. ui.getNodeBounds(id, outInt32Array?) (non-retaining leaf, §7.2 via op 63 layoutOf)
        let bounds_ops = ops;
        let bounds_fn: Rc<HostFn> = Rc::new(move |cx, call| {
            let id_val = call.arg(cx, 0);
            let id = id_val
                .as_int32()
                .unwrap_or_else(|| cx.to_number(id_val).unwrap_or(0.0) as i32);
            let rect = if bounds_ops.supports_op(63) {
                match bounds_ops.dispatch(63, &[OpArg::Integer(i64::from(id))]) {
                    Ok(OpResult::Bytes(bytes)) if bytes.len() >= 16 => {
                        let f = |i: usize| {
                            f32::from_le_bytes([
                                bytes[i * 4],
                                bytes[i * 4 + 1],
                                bytes[i * 4 + 2],
                                bytes[i * 4 + 3],
                            ]) as i32
                        };
                        Some((f(0), f(1), f(2), f(3)))
                    }
                    _ => None,
                }
            } else {
                None
            };

            if call.argc() >= 2 && !call.arg(cx, 1).is_undefined() && !call.arg(cx, 1).is_null() {
                let out_arg = call.arg(cx, 1);
                let Some(obj) = out_arg.as_object() else {
                    return Err(throw_err(
                        cx,
                        ErrorKind::Type,
                        "getNodeBounds out argument expects an Int32Array(4)",
                    ));
                };
                let Some((ElementKind::Int32, buf_id, byte_offset, Some(len))) =
                    cx.typed_array_view(obj)
                else {
                    return Err(throw_err(
                        cx,
                        ErrorKind::Type,
                        "getNodeBounds out argument expects an attached Int32Array",
                    ));
                };
                if len < 4 {
                    return Err(throw_err(
                        cx,
                        ErrorKind::Range,
                        "getNodeBounds Int32Array must have length >= 4",
                    ));
                }
                let Some((x, y, w, h)) = rect else {
                    return Ok(Value::FALSE);
                };
                let mut raw = [0u8; 16];
                raw[0..4].copy_from_slice(&x.to_le_bytes());
                raw[4..8].copy_from_slice(&y.to_le_bytes());
                raw[8..12].copy_from_slice(&w.to_le_bytes());
                raw[12..16].copy_from_slice(&h.to_le_bytes());
                cx.array_buffer_write(buf_id, byte_offset, &raw)?;
                return Ok(Value::TRUE);
            }

            let Some((x, y, w, h)) = rect else {
                return Ok(Value::NULL);
            };
            cx.scope(|rs| -> Result<Value, Throw> {
                let obj = rs.new_object().map_err(|e| heap_throw(rs.cx(), e))?;
                define_data(rs.cx(), *obj, "x", Value::int32(x))?;
                define_data(rs.cx(), *obj, "y", Value::int32(y))?;
                define_data(rs.cx(), *obj, "w", Value::int32(w))?;
                define_data(rs.cx(), *obj, "h", Value::int32(h))?;
                Ok(obj.into())
            })
        });
        let f_bounds = s
            .cx()
            .new_host_function_non_retaining("getNodeBounds", 2, &[], bounds_fn)
            .map_err(|e| heap_throw(s.cx(), e))?;
        define_data(s.cx(), ui_obj, "getNodeBounds", Value::object(f_bounds))?;

        Ok(())
    })
}

/// Decodes a little-endian `Int32Array` Perceus-UI command buffer and dispatches
/// each command directly into `OpContext::dispatch`.
fn flush_command_bytes_to_ops(
    ops: &OpContext,
    raw_bytes: &[u8],
) -> Result<(u32, u32), &'static str> {
    let word_count = raw_bytes.len() / 4;
    let word_at = |idx: usize| -> i32 {
        let b = idx * 4;
        i32::from_le_bytes([
            raw_bytes[b],
            raw_bytes[b + 1],
            raw_bytes[b + 2],
            raw_bytes[b + 3],
        ])
    };
    let mut pc = 0usize;
    let mut executed = 0u32;
    let mut destroys = 0u32;

    while pc < word_count {
        let opcode = word_at(pc);
        match opcode {
            CMD_NOP => {
                pc += 1;
            }
            CMD_CREATE_NODE => {
                if pc + 2 > word_count {
                    return Err("truncated CMD_CREATE_NODE");
                }
                let node_type = word_at(pc + 1);
                ops.dispatch(1, &[OpArg::Integer(i64::from(node_type))])
                    .map_err(|_| "CMD_CREATE_NODE failed")?;
                pc += 2;
                executed += 1;
            }
            CMD_CREATE_NODE_WITH_ID => {
                if pc + 3 > word_count {
                    return Err("truncated CMD_CREATE_NODE_WITH_ID");
                }
                let node_type = word_at(pc + 2);
                ops.dispatch(1, &[OpArg::Integer(i64::from(node_type))])
                    .map_err(|_| "CMD_CREATE_NODE_WITH_ID failed")?;
                pc += 3;
                executed += 1;
            }
            CMD_DESTROY_NODE => {
                if pc + 2 > word_count {
                    return Err("truncated CMD_DESTROY_NODE");
                }
                let id = word_at(pc + 1);
                ops.dispatch(2, &[OpArg::Integer(i64::from(id))])
                    .map_err(|_| "CMD_DESTROY_NODE failed")?;
                pc += 2;
                executed += 1;
                destroys += 1;
            }
            CMD_INSERT_BEFORE => {
                if pc + 4 > word_count {
                    return Err("truncated CMD_INSERT_BEFORE");
                }
                let parent = word_at(pc + 1);
                let child = word_at(pc + 2);
                let anchor = word_at(pc + 3);
                ops.dispatch(
                    3,
                    &[
                        OpArg::Integer(i64::from(parent)),
                        OpArg::Integer(i64::from(child)),
                        OpArg::Integer(i64::from(anchor)),
                    ],
                )
                .map_err(|_| "CMD_INSERT_BEFORE failed")?;
                pc += 4;
                executed += 1;
            }
            CMD_REMOVE_CHILD => {
                if pc + 3 > word_count {
                    return Err("truncated CMD_REMOVE_CHILD");
                }
                let parent = word_at(pc + 1);
                let child = word_at(pc + 2);
                ops.dispatch(
                    4,
                    &[
                        OpArg::Integer(i64::from(parent)),
                        OpArg::Integer(i64::from(child)),
                    ],
                )
                .map_err(|_| "CMD_REMOVE_CHILD failed")?;
                pc += 3;
                executed += 1;
            }
            CMD_SET_STYLE => {
                if pc + 3 > word_count {
                    return Err("truncated CMD_SET_STYLE");
                }
                let id = word_at(pc + 1);
                let style_id = word_at(pc + 2);
                ops.dispatch(
                    5,
                    &[
                        OpArg::Integer(i64::from(id)),
                        OpArg::Integer(i64::from(style_id)),
                    ],
                )
                .map_err(|_| "CMD_SET_STYLE failed")?;
                pc += 3;
                executed += 1;
            }
            CMD_SET_PROP_BITS => {
                if pc + 5 > word_count {
                    return Err("truncated CMD_SET_PROP_BITS");
                }
                let id = word_at(pc + 1);
                let prop_id = word_at(pc + 2);
                let lo = word_at(pc + 3) as u32;
                let hi = word_at(pc + 4) as u32;
                let value = f64::from_bits(u64::from(lo) | (u64::from(hi) << 32));
                ops.dispatch(
                    6,
                    &[
                        OpArg::Integer(i64::from(id)),
                        OpArg::Integer(i64::from(prop_id)),
                        OpArg::Real(value),
                    ],
                )
                .map_err(|_| "CMD_SET_PROP_BITS failed")?;
                pc += 5;
                executed += 1;
            }
            CMD_SET_PROP_INT => {
                if pc + 4 > word_count {
                    return Err("truncated CMD_SET_PROP_INT");
                }
                let id = word_at(pc + 1);
                let prop_id = word_at(pc + 2);
                let val = word_at(pc + 3);
                ops.dispatch(
                    6,
                    &[
                        OpArg::Integer(i64::from(id)),
                        OpArg::Integer(i64::from(prop_id)),
                        OpArg::Real(f64::from(val)),
                    ],
                )
                .map_err(|_| "CMD_SET_PROP_INT failed")?;
                pc += 4;
                executed += 1;
            }
            CMD_SET_IMAGE => {
                if pc + 3 > word_count {
                    return Err("truncated CMD_SET_IMAGE");
                }
                let id = word_at(pc + 1);
                let tex = word_at(pc + 2);
                ops.dispatch(
                    10,
                    &[
                        OpArg::Integer(i64::from(id)),
                        OpArg::Integer(i64::from(tex)),
                    ],
                )
                .map_err(|_| "CMD_SET_IMAGE failed")?;
                pc += 3;
                executed += 1;
            }
            CMD_SET_FOCUS => {
                if pc + 2 > word_count {
                    return Err("truncated CMD_SET_FOCUS");
                }
                let id = word_at(pc + 1);
                ops.dispatch(13, &[OpArg::Integer(i64::from(id))])
                    .map_err(|_| "CMD_SET_FOCUS failed")?;
                pc += 2;
                executed += 1;
            }
            CMD_SET_ACTIVE => {
                if pc + 3 > word_count {
                    return Err("truncated CMD_SET_ACTIVE");
                }
                let id = word_at(pc + 1);
                let on = word_at(pc + 2);
                ops.dispatch(
                    26,
                    &[
                        OpArg::Integer(i64::from(id)),
                        OpArg::Integer(if on != 0 { 1 } else { 0 }),
                    ],
                )
                .map_err(|_| "CMD_SET_ACTIVE failed")?;
                pc += 3;
                executed += 1;
            }
            CMD_SET_NODE_BOUNDS => {
                if pc + 6 > word_count {
                    return Err("truncated CMD_SET_NODE_BOUNDS");
                }
                // PocketJS computes layout natively; ignore synthetic headless bounds hints.
                pc += 6;
                executed += 1;
            }
            CMD_SET_TEXT_UTF8 => {
                if pc + 3 > word_count {
                    return Err("truncated CMD_SET_TEXT_UTF8");
                }
                let id = word_at(pc + 1);
                let byte_len_i32 = word_at(pc + 2);
                if byte_len_i32 < 0 {
                    return Err("negative CMD_SET_TEXT_UTF8 byte_len");
                }
                let byte_len = byte_len_i32 as usize;
                let text_words = byte_len.div_ceil(4);
                if pc + 3 + text_words > word_count {
                    return Err("truncated CMD_SET_TEXT_UTF8 payload");
                }
                let byte_start = (pc + 3) * 4;
                let utf8 = &raw_bytes[byte_start..byte_start + byte_len];
                if core::str::from_utf8(utf8).is_err() {
                    return Err("invalid UTF-8 in CMD_SET_TEXT_UTF8");
                }
                ops.dispatch(7, &[OpArg::Integer(i64::from(id)), OpArg::Bytes(utf8)])
                    .map_err(|_| "CMD_SET_TEXT_UTF8 failed")?;
                pc += 3 + text_words;
                executed += 1;
            }
            _ => return Err("unknown opcode in UI command buffer"),
        }
    }

    Ok((executed, destroys))
}

/// Mounts a Protocol v1 application if `ui.__pui_mount(app)` was called during
/// script evaluation (`implementation.md` §7.1).
pub fn try_mount_pui_app(
    rt: &mut Runtime,
    slot: &Rc<RefCell<PuiMountSlot>>,
    manual_gc: bool,
) -> Result<Option<PuiAppState>, String> {
    let (mount_count, app_handle) = {
        let st = slot.borrow();
        (st.mount_count, st.app_handle)
    };
    if mount_count == 0 {
        return Ok(None);
    }
    if mount_count > 1 {
        return Err(format!(
            "ui.__pui_mount was called {mount_count} times (expected 1)"
        ));
    }
    let Some(app_handle) = app_handle else {
        return Err(String::from("ui.__pui_mount handle missing"));
    };

    let (
        schema,
        fn_init,
        fn_pre,
        fn_step,
        fn_view,
        fn_post,
        fn_checkpoint,
        fn_recover,
        fn_deliver,
        fn_encode,
        fn_decode,
        fn_migrate,
        next_wake,
    ) = rt.scope(|scope| {
        let app_val = scope.cx().held(app_handle);
        let app_obj = scope
            .cx()
            .to_object(app_val)
            .map_err(|_| String::from("ui.__pui_mount app is not an object"))?;
        let rooted_app = scope.root_object(app_obj);

        let ver_val = scope
            .get_str(*rooted_app, "version")
            .map_err(|_| String::from("failed reading app.version"))?;
        let version = ver_val
            .get()
            .as_int32()
            .or_else(|| {
                if ver_val.get().is_double() {
                    Some(f64::from_bits(ver_val.get().bits()) as i32)
                } else {
                    None
                }
            })
            .unwrap_or(-1);
        if version != PROTOCOL_VERSION as i32 {
            return Err(format!(
                "unsupported Perceus-UI protocol version {version} (host supports {PROTOCOL_VERSION})"
            ));
        }

        let schema_val = scope
            .get_str(*rooted_app, "schema")
            .map_err(|_| String::from("failed reading app.schema"))?;
        let schema = if schema_val.get().is_undefined() || schema_val.get().is_null() {
            String::new()
        } else if let Some(s) = scope.cx().string_lossy(schema_val.get()) {
            s
        } else {
            let s_val = scope
                .cx()
                .to_string(schema_val.get())
                .map_err(|_| String::from("failed converting app.schema to string"))?;
            scope.cx().string_lossy(s_val).unwrap_or_default()
        };

        let fn_init = extract_required_method(scope, *rooted_app, "init")?;
        let fn_pre = extract_required_method(scope, *rooted_app, "pre")?;
        let fn_step = extract_required_method(scope, *rooted_app, "step")?;
        let fn_view = extract_required_method(scope, *rooted_app, "view")?;
        let fn_post = extract_required_method(scope, *rooted_app, "post")?;
        let fn_checkpoint = extract_optional_method(scope, *rooted_app, "checkpoint")?;
        let fn_recover = extract_optional_method(scope, *rooted_app, "recover")?;
        let fn_deliver = extract_optional_method(scope, *rooted_app, "deliver")?;
        let fn_encode = extract_optional_method(scope, *rooted_app, "encode")?;
        let fn_decode = extract_optional_method(scope, *rooted_app, "decode")?;
        let fn_migrate = extract_optional_method(scope, *rooted_app, "migrate")?;

        // Mount sequence (§7.1):
        // 1. model = app.init()
        let init_fn = scope.cx().held(fn_init);
        let init_model = scope
            .call(init_fn, app_val, &[])
            .map_err(|_| String::from("app.init() threw during mount"))?;
        // 2. set_linear_state_cloned(model)
        scope
            .set_linear_state_cloned(init_model.get())
            .map_err(|e| format!("set_linear_state_cloned failed: {e}"))?;
        // 3. app.view(root) (borrowing)
        let view_fn = scope.cx().held(fn_view);
        let root = scope.linear_state();
        scope
            .call_borrow(view_fn, Value::UNDEFINED, root)
            .map_err(|_| String::from("app.view() threw during mount"))?;
        // 4. app.checkpoint(root) (borrowing)
        if let Some(cp_h) = fn_checkpoint {
            let cp_fn = scope.cx().held(cp_h);
            let root = scope.linear_state();
            scope
                .call_borrow(cp_fn, Value::UNDEFINED, root)
                .map_err(|_| String::from("app.checkpoint() threw during mount"))?;
        }
        // 5. wake = app.post()
        let post_fn = scope.cx().held(fn_post);
        let wake_val = scope
            .call(post_fn, app_val, &[])
            .map_err(|_| String::from("app.post() threw during mount"))?;
        let next_wake = value_to_wake_i64(scope.cx(), wake_val.get())
            .map_err(|_| String::from("app.post() returned invalid wake value"))?;

        Ok((
            schema,
            fn_init,
            fn_pre,
            fn_step,
            fn_view,
            fn_post,
            fn_checkpoint,
            fn_recover,
            fn_deliver,
            fn_encode,
            fn_decode,
            fn_migrate,
            next_wake,
        ))
    })?;

    // 6. Drain microtask jobs
    rt.run_jobs().map_err(|t| format_throw(rt, t))?;

    // Switch to manual GC policy (`implementation.md` §8.2 & §10):
    // steady-state active frames never trigger growth-based GC pauses;
    // collection runs only on idle frames or at page changes.
    if manual_gc {
        rt.heap_mut().set_gc_manual(true);
    }

    // Clear any mount-time destroy burst counters.
    {
        let mut st = slot.borrow_mut();
        st.destroy_burst_count = 0;
        st.page_change_gc_pending = false;
    }

    Ok(Some(PuiAppState {
        schema,
        app_handle,
        fn_init,
        fn_pre,
        fn_step,
        fn_view,
        fn_post,
        fn_checkpoint,
        fn_recover,
        fn_deliver,
        fn_encode,
        fn_decode,
        fn_migrate,
        tick: 0,
        next_wake,
        last_buttons: 0,
        had_touches_last_frame: false,
        gc_dirty: false,
        cached_touch_arrays: [None; MAX_CACHED_TOUCH_ARITY],
        counters: PuiFrameCounters {
            next_wake,
            ..PuiFrameCounters::default()
        },
    }))
}

fn prepare_cached_touch_arrays(
    rt: &mut Runtime,
    cache: &mut [Option<(Handle, Handle)>; MAX_CACHED_TOUCH_ARITY],
    touches: &[u32],
    hits: &[i32],
) -> Result<(Value, Value), Throw> {
    let len = touches.len();
    debug_assert!((1..=MAX_CACHED_TOUCH_ARITY).contains(&len));
    let slot_idx = len - 1;

    if let Some((t_h, h_h)) = cache[slot_idx] {
        let t_val = rt.held(t_h);
        let h_val = rt.held(h_h);
        let t_obj = t_val.as_object().expect("cached touches is Array");
        let h_obj = h_val.as_object().expect("cached hits is Array");
        let mut cx = rt.native_cx();
        for (i, &word) in touches.iter().enumerate() {
            if let Some(key) = PropertyKey::index(i as u32) {
                cx.set(t_obj, key, u32_val(word), t_val)?;
                let hit = hits.get(i).copied().unwrap_or(0);
                cx.set(h_obj, key, Value::int32(hit), h_val)?;
            }
        }
        return Ok((t_val, h_val));
    }

    let (t_h, h_h) = rt.scope(|s| -> Result<(Handle, Handle), Throw> {
        let mut t_vals = [Value::UNDEFINED; MAX_CACHED_TOUCH_ARITY];
        let mut h_vals = [Value::UNDEFINED; MAX_CACHED_TOUCH_ARITY];
        for (i, &word) in touches.iter().enumerate() {
            t_vals[i] = u32_val(word);
            h_vals[i] = Value::int32(hits.get(i).copied().unwrap_or(0));
        }
        let t_arr = s.new_array_from(&t_vals[..len])?;
        let h_arr = s.new_array_from(&h_vals[..len])?;
        Ok((s.hold(t_arr.into()), s.hold(h_arr.into())))
    })?;
    cache[slot_idx] = Some((t_h, h_h));
    Ok((rt.held(t_h), rt.held(h_h)))
}

/// Executes one frame tick for a mounted Protocol v1 application:
/// - polls hardware bridge in Rust with zero JS allocations;
/// - skips entering JavaScript completely on idle frames (running manual GC
///   only if previous active work left GC garbage or requested page-change GC);
/// - passes all touch contacts and hits using cached zero-allocation JS arrays;
/// - respects `pre`'s `PRE_FLAG_STEP | PRE_FLAG_VIEW | PRE_FLAG_CHECKPOINT` bitmask;
/// - recovers cleanly when `step` throws (`E2`: `step_linear_atomic` in dev mode,
///   `app.recover(err)` in production mode);
/// - drains promise microtasks and triggers manual GC at page transitions.
pub fn drive_pui_frame(
    rt: &mut Runtime,
    pui: &mut PuiAppState,
    slot: &Rc<RefCell<PuiMountSlot>>,
    m5_ports: &Rc<RefCell<M5PortState>>,
    frame: &GuestFrame<'_>,
    dev_atomic_mode: bool,
    manual_gc: bool,
    log_fn: Option<fn(i32, &[u8])>,
) -> Result<(), String> {
    pui.tick = pui.tick.saturating_add(1);
    let tick = pui.tick;
    pui.counters.last_tick = tick;

    // Poll hardware sensors/RTC/battery in pure Rust BEFORE idle-frame check.
    let has_port_events = m5_ports.borrow_mut().poll_bridge();

    let button_edge = frame.buttons != pui.last_buttons;
    let has_touches = !frame.touches.is_empty();
    let touch_release_edge = pui.had_touches_last_frame && !has_touches;
    let has_ext_input = frame.analog != 0
        || frame.right_analog != 0
        || !frame.axis_deltas.is_empty()
        || !frame.text.is_empty()
        || frame.pointer.is_some();
    let wake_due = pui.next_wake >= 0 && (tick as i64) >= pui.next_wake;

    if !button_edge
        && !has_touches
        && !touch_release_edge
        && !has_ext_input
        && !wake_due
        && !has_port_events
    {
        pui.counters.idle_frames_skipped += 1;
        let page_gc = {
            let mut st = slot.borrow_mut();
            let flag = st.page_change_gc_pending;
            st.page_change_gc_pending = false;
            flag
        };
        if manual_gc && (pui.gc_dirty || page_gc) {
            rt.run_gc();
            pui.counters.manual_gc_runs += 1;
            pui.gc_dirty = false;
        }
        return Ok(());
    }

    pui.last_buttons = frame.buttons;
    pui.had_touches_last_frame = has_touches;
    pui.counters.active_frames += 1;
    slot.borrow_mut().destroy_burst_count = 0;

    // Snapshot live GC-managed counts before this active tick ONLY when manual GC
    // is enabled and `gc_dirty` is not already latched; once latched, scanning the
    // full heap arena twice per frame is redundant (~2 ms/frame on ESP32-S3).
    let track_gc_dirty = manual_gc && !pui.gc_dirty;
    let (before_live_objs, before_live_strs) = if track_gc_dirty {
        let before_rep = rt.memory_report();
        (before_rep.objects.live, before_rep.strings.live)
    } else {
        (0, 0)
    };

    // Deliver any active hardware streams (`m5.imu.samples`, `m5.power.status`)
    // before `app.pre` drains stream events.
    if has_port_events {
        let stream_res = {
            let mut cx = rt.native_cx();
            deliver_active_streams(&mut cx, m5_ports)
        };
        if let Err(thrown) = stream_res {
            let msg = format!("port stream delivery error: {}", format_throw(rt, thrown));
            if let Some(f) = log_fn {
                f(4, msg.as_bytes());
            }
        }
    }

    let app_val = rt.held(pui.app_handle);
    let pre_fn = rt.held(pui.fn_pre);
    let tick_val = i32::try_from(tick).map_or_else(|_| Value::number(tick as f64), Value::int32);
    let btn_val = u32_val(frame.buttons);

    // Filter primary-surface touches (or forward all when `touch_surfaces` is empty).
    let flags_raw = if frame.touches.is_empty() {
        rt.call(
            pre_fn,
            app_val,
            &[tick_val, btn_val, Value::NULL, Value::NULL],
        )
        .map_err(|t| format!("app.pre threw: {}", format_throw(rt, t)))?
    } else if frame.touches.len() <= MAX_CACHED_TOUCH_ARITY {
        let (t_val, h_val) = prepare_cached_touch_arrays(
            rt,
            &mut pui.cached_touch_arrays,
            frame.touches,
            frame.hits,
        )
        .map_err(|t| format!("pre touch array setup threw: {}", format_throw(rt, t)))?;
        rt.call(pre_fn, app_val, &[tick_val, btn_val, t_val, h_val])
            .map_err(|t| format!("app.pre threw: {}", format_throw(rt, t)))?
    } else {
        rt.scope(|s| -> Result<Value, Throw> {
            let t_vals: Vec<Value> = frame.touches.iter().map(|&w| u32_val(w)).collect();
            let h_vals: Vec<Value> = (0..frame.touches.len())
                .map(|i| Value::int32(frame.hits.get(i).copied().unwrap_or(0)))
                .collect();
            let t_arr = s.new_array_from(&t_vals)?;
            let h_arr = s.new_array_from(&h_vals)?;
            let res = s.call(
                pre_fn,
                app_val,
                &[tick_val, btn_val, t_arr.into(), h_arr.into()],
            )?;
            Ok(res.get())
        })
        .map_err(|t| format!("app.pre threw: {}", format_throw(rt, t)))?
    };

    let flags = value_to_u32_flags(rt, flags_raw)
        .map_err(|t| format!("invalid app.pre flags: {}", format_throw(rt, t)))?;

    let mut painted_by_recovery = false;

    // Step phase (bit 0): owning linear call with E2 throwing-step recovery.
    if (flags & PRE_FLAG_STEP) != 0 {
        let step_fn = rt.held(pui.fn_step);
        if dev_atomic_mode {
            if let Err(throw) = rt.step_linear_atomic(step_fn, &[]) {
                let err_msg = format_throw(rt, throw);
                if let Some(f) = log_fn {
                    f(4, err_msg.as_bytes());
                }
                if let Some(rec_h) = pui.fn_recover {
                    let _ = rt.scope(|s| -> Result<(), Throw> {
                        let rec_fn = s.cx().held(rec_h);
                        let msg_s = s.new_string(&err_msg).map_err(|e| heap_throw(s.cx(), e))?;
                        let _ = s.call(rec_fn, app_val, &[*msg_s])?;
                        Ok(())
                    });
                }
                let view_fn = rt.held(pui.fn_view);
                let root = rt.linear_state();
                if let Err(vt) = rt.call_borrow(view_fn, Value::UNDEFINED, root) {
                    pui.counters.view_errors += 1;
                    let vmsg = format_throw(rt, vt);
                    if let Some(f) = log_fn {
                        f(4, vmsg.as_bytes());
                    }
                }
                pui.counters.step_recoveries += 1;
                painted_by_recovery = true;
            }
        } else {
            let state = rt.take_linear_state();
            match rt.call_linear(step_fn, Value::UNDEFINED, state, &[]) {
                Ok(next_state) => {
                    rt.set_linear_state(next_state);
                }
                Err(throw) => {
                    let err_msg = format_throw(rt, throw);
                    if let Some(f) = log_fn {
                        f(4, err_msg.as_bytes());
                    }
                    let Some(rec_h) = pui.fn_recover else {
                        return Err(format!("app.step threw without app.recover: {err_msg}"));
                    };
                    let rec_res = rt.scope(|s| -> Result<(), Throw> {
                        let rec_fn = s.cx().held(rec_h);
                        let msg_s = s.new_string(&err_msg).map_err(|e| heap_throw(s.cx(), e))?;
                        let recovered = s.call(rec_fn, app_val, &[*msg_s])?;
                        s.set_linear_state_cloned(recovered.get())
                            .map_err(|e| heap_throw(s.cx(), e))?;
                        Ok(())
                    });
                    if let Err(rt_err) = rec_res {
                        return Err(format!(
                            "app.recover failed after step error ({err_msg}): {}",
                            format_throw(rt, rt_err)
                        ));
                    }
                    let view_fn = rt.held(pui.fn_view);
                    let root = rt.linear_state();
                    if let Err(vt) = rt.call_borrow(view_fn, Value::UNDEFINED, root) {
                        pui.counters.view_errors += 1;
                        let vmsg = format_throw(rt, vt);
                        if let Some(f) = log_fn {
                            f(4, vmsg.as_bytes());
                        }
                    }
                    pui.counters.step_recoveries += 1;
                    painted_by_recovery = true;
                }
            }
        }
    }

    // View phase (bit 0 | bit 1): borrowing call; root stays untouched if view throws.
    if ((flags & (PRE_FLAG_STEP | PRE_FLAG_VIEW)) != 0) && !painted_by_recovery {
        let view_fn = rt.held(pui.fn_view);
        let root = rt.linear_state();
        if let Err(vt) = rt.call_borrow(view_fn, Value::UNDEFINED, root) {
            pui.counters.view_errors += 1;
            let vmsg = format_throw(rt, vt);
            if let Some(f) = log_fn {
                f(4, vmsg.as_bytes());
            }
        }
    }

    // Checkpoint phase (bit 2): borrowing call.
    if (flags & PRE_FLAG_CHECKPOINT) != 0
        && let Some(cp_h) = pui.fn_checkpoint
    {
        let cp_fn = rt.held(cp_h);
        let root = rt.linear_state();
        rt.call_borrow(cp_fn, Value::UNDEFINED, root)
            .map_err(|t| format!("app.checkpoint threw: {}", format_throw(rt, t)))?;
    }

    // Post phase: flush ports/commands and compute next wake tick.
    let post_fn = rt.held(pui.fn_post);
    let wake_raw = rt
        .call(post_fn, app_val, &[])
        .map_err(|t| format!("app.post threw: {}", format_throw(rt, t)))?;
    pui.next_wake = value_to_wake_i64(&mut rt.native_cx(), wake_raw)
        .map_err(|t| format!("app.post returned invalid wake: {}", format_throw(rt, t)))?;
    pui.counters.next_wake = pui.next_wake;

    // Drain promise microtasks at frame boundary.
    rt.run_jobs()
        .map_err(|t| format!("microtask job threw: {}", format_throw(rt, t)))?;

    // Track whether non-Perceus heap allocations accrued this tick.
    if track_gc_dirty {
        let after_rep = rt.memory_report();
        if after_rep.objects.live > before_live_objs || after_rep.strings.live > before_live_strs {
            pui.gc_dirty = true;
        }
    }

    // Manual GC at page transitions (`implementation.md` §8.2 & §10).
    let run_page_gc = {
        let mut st = slot.borrow_mut();
        let triggered =
            st.page_change_gc_pending || st.destroy_burst_count >= PAGE_CHANGE_DESTROY_THRESHOLD;
        st.page_change_gc_pending = false;
        st.destroy_burst_count = 0;
        triggered
    };
    if manual_gc && run_page_gc {
        rt.run_gc();
        pui.counters.manual_gc_runs += 1;
        pui.gc_dirty = false;
    }

    Ok(())
}
