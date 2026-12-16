//! PocketJS `Guest` implementation over `quickjs-oxide-core` (`no_std` + `alloc`).
//!
//! Uses precompiled Oxide bytecode (`OXBC` v4) without embedding a JS parser/compiler
//! on device, zero-copy immutable Flash `ArrayBuffer` for `globalThis.__pak`,
//! Perceus RC eager drop & in-place reuse, and `RuntimeOptions::low_memory()`.

#![cfg_attr(not(feature = "std"), no_std)]
extern crate alloc;
#[cfg(all(test, not(feature = "std")))]
extern crate std;

pub mod ports;
pub mod pui;

use alloc::{boxed::Box, format, rc::Rc, string::String, vec::Vec};
use core::cell::RefCell;

use oxide_core::bytecode::image::{self, LoadError};
use oxide_core::heap::buffer::ElementKind;
use oxide_core::heap::report::{MemoryReport, PerceusStats};
use oxide_core::host::{Host, Monotonic, Stream};
use oxide_core::vm::native::{HostFn, NativeCall};
use oxide_core::{
    AtomMode, ErrorKind, Handle, HeapError, NativeCx, ObjectId, PropertyDescriptor, PropertyKey,
    Runtime, RuntimeOptions, Throw, Value,
};
use pocket_drivers::{
    MotionState, TextEvent,
    abi::{
        POCKET_TEXT_COMMIT, POCKET_TEXT_COMPOSITION, POCKET_TEXT_COMPOSITION_END,
        POCKET_TEXT_KEY_DOWN, POCKET_TEXT_KEY_UP,
    },
};
use pocket_runtime::generated_ops::{
    ArgKind, BINDING_GENERATION, IDF_OPS, OP_DESCRIPTORS, OpDescriptor, ResultKind,
};
use pocket_runtime::{
    Guest, GuestEnvironment, GuestFrame, OpArg, OpContext, OpResult, RuntimeError,
};

pub use ports::{BridgeValue, M5DeviceBridge, M5PortState};
pub use pui::{PuiFrameCounters, PuiMountSlot};

/// Canonical `SHA-256("quickjs-oxide-core-oxbc-v4")` engine ABI label accepted
/// in `QJBC` v1 envelopes alongside the exact semantic `OXBC` format fingerprint
/// (`docs/perceus-ui/implementation.md` §8.2 & §8.4).
pub const OXIDE_ENGINE_ABI_V4_SHA256: [u8; 32] = [
    0xf5, 0xfe, 0x5d, 0xb5, 0x49, 0xd8, 0x2b, 0x66, 0x0d, 0x03, 0xda, 0x40, 0x0a, 0x5f, 0x3f,
    0xb6, 0x58, 0x33, 0xec, 0x5b, 0xd0, 0x7a, 0x45, 0xae, 0x00, 0xcf, 0x24, 0xcd, 0x45, 0xbe,
    0xce, 0x9a,
];

/// Returns the 32-byte bytecode format fingerprint expected by this `oxide-core`
/// build (`docs/perceus-ui/implementation.md` §8.4).
pub const fn engine_fingerprint() -> [u8; 32] {
    image::image_engine_fingerprint()
}

fn hex_prefix8(bytes: &[u8; 32]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7]
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BindingProfile {
    #[default]
    Canonical,
    Idf,
}

#[derive(Clone, Copy, Debug)]
pub struct OxideGuestConfig {
    pub profile: BindingProfile,
    pub heap_limit: usize,
    pub min_heap: usize,
    pub gc_growth: f64,
    pub compact_frag_pct: u8,
    pub stack_limit: u32,
    pub native_stack_budget: usize,
    pub low_memory: bool,
    /// When `true` (default), Protocol v1 apps disable growth-triggered GC
    /// during active frames and run manual collection only on idle frames or
    /// page changes (`docs/perceus-ui/implementation.md` §8.2 & §10).
    pub manual_gc: bool,
    /// When `true`, Protocol v1 steps use `Runtime::step_linear_atomic` (`E2`)
    /// so a throwing step restores the exact pre-step model root.
    pub dev_atomic_mode: bool,
    pub monotonic_ns: Option<fn() -> u64>,
    pub log_fn: Option<fn(i32, &[u8])>,
}

impl Default for OxideGuestConfig {
    fn default() -> Self {
        let low = RuntimeOptions::low_memory();
        Self {
            profile: BindingProfile::Idf,
            heap_limit: 4 * 1024 * 1024,
            min_heap: low.min_heap,
            gc_growth: low.growth,
            compact_frag_pct: low.compact_fragmentation_pct,
            stack_limit: 16_384,
            native_stack_budget: 128 * 1024,
            low_memory: true,
            manual_gc: false,
            dev_atomic_mode: false,
            monotonic_ns: None,
            log_fn: None,
        }
    }
}

struct OxideHost {
    monotonic_ns: Option<fn() -> u64>,
    log_fn: Option<fn(i32, &[u8])>,
}

impl Host for OxideHost {
    fn write(&mut self, stream: Stream, text: &[u8]) {
        if let Some(f) = self.log_fn {
            let level = match stream {
                Stream::Stdout => 1,
                Stream::Stderr => 4,
            };
            f(level, text);
        }
    }

    fn now_ms(&mut self) -> f64 {
        self.monotonic_ns
            .map_or(0.0, |f| (f() as f64) / 1_000_000.0)
    }

    fn performance_now_ms(&mut self) -> f64 {
        self.monotonic_ns
            .map_or(0.0, |f| (f() as f64) / 1_000_000.0)
    }

    fn monotonic(&mut self) -> Monotonic {
        match self.monotonic_ns {
            Some(f) => Monotonic::new(f),
            None => Monotonic::NONE,
        }
    }
}

#[derive(Clone, Copy)]
struct FrameKeys {
    frame: PropertyKey,
    axis: PropertyKey,
    delta: PropertyKey,
    kind: PropertyKey,
    text: PropertyKey,
    selection_start: PropertyKey,
    selection_end: PropertyKey,
    repeat: PropertyKey,
    surface: PropertyKey,
    x: PropertyKey,
    y: PropertyKey,
    buttons: PropertyKey,
    scroll_x: PropertyKey,
    scroll_y: PropertyKey,
    timestamp: PropertyKey,
    value: PropertyKey,
    quality: PropertyKey,
    accuracy: PropertyKey,
    reference_frame: PropertyKey,
    epoch: PropertyKey,
    heading: PropertyKey,
    gravity_direction: PropertyKey,
    inclination: PropertyKey,
    linear_acceleration: PropertyKey,
    rotation_rate: PropertyKey,
    orientation: PropertyKey,
    screen_rotation: PropertyKey,
    tilt: PropertyKey,
    angles: PropertyKey,
}

impl FrameKeys {
    fn pin_all(cx: &mut NativeCx<'_>) -> Result<Self, HeapError> {
        let prev = cx.heap_mut().set_atom_mode(AtomMode::Pin);
        let res = (|| {
            Ok(Self {
                frame: cx.key_latin1(b"frame")?,
                axis: cx.key_latin1(b"axis")?,
                delta: cx.key_latin1(b"delta")?,
                kind: cx.key_latin1(b"kind")?,
                text: cx.key_latin1(b"text")?,
                selection_start: cx.key_latin1(b"selectionStart")?,
                selection_end: cx.key_latin1(b"selectionEnd")?,
                repeat: cx.key_latin1(b"repeat")?,
                surface: cx.key_latin1(b"surface")?,
                x: cx.key_latin1(b"x")?,
                y: cx.key_latin1(b"y")?,
                buttons: cx.key_latin1(b"buttons")?,
                scroll_x: cx.key_latin1(b"scrollX")?,
                scroll_y: cx.key_latin1(b"scrollY")?,
                timestamp: cx.key_latin1(b"timestamp")?,
                value: cx.key_latin1(b"value")?,
                quality: cx.key_latin1(b"quality")?,
                accuracy: cx.key_latin1(b"accuracy")?,
                reference_frame: cx.key_latin1(b"referenceFrame")?,
                epoch: cx.key_latin1(b"epoch")?,
                heading: cx.key_latin1(b"heading")?,
                gravity_direction: cx.key_latin1(b"gravityDirection")?,
                inclination: cx.key_latin1(b"inclination")?,
                linear_acceleration: cx.key_latin1(b"linearAcceleration")?,
                rotation_rate: cx.key_latin1(b"rotationRate")?,
                orientation: cx.key_latin1(b"orientation")?,
                screen_rotation: cx.key_latin1(b"screenRotation")?,
                tilt: cx.key_latin1(b"tilt")?,
                angles: cx.key_latin1(b"angles")?,
            })
        })();
        cx.heap_mut().set_atom_mode(prev);
        res
    }
}

pub struct OxideGuestInner {
    pub runtime: Option<Runtime>,
    pub config: OxideGuestConfig,
    pub last_error: Option<String>,
    pak_handle: Option<Handle>,
    frame_handle: Option<Handle>,
    empty_array_handle: Option<Handle>,
    frame_keys: Option<FrameKeys>,
    // Protocol v1 (Perceus-UI `ui.__pui_mount`)
    pui_slot: Rc<RefCell<PuiMountSlot>>,
    pui_app: Option<pui::PuiAppState>,
    // Device ports (`ui.__pui_ports`) & deferred legacy `globalThis.m5` hooks
    m5_ports: Rc<RefCell<M5PortState>>,
    deferred_m5_fns: Option<(Rc<HostFn>, Rc<HostFn>, Rc<HostFn>)>,
    // Legacy `ui.__mountLinear` fallback
    linear_cached: bool,
    linear_steps: Vec<Handle>,
    linear_views: Vec<Handle>,
    linear_steps_buf: Vec<Value>,
    linear_views_buf: Vec<Value>,
    linear_step_mask: Rc<core::cell::Cell<u64>>,
    linear_pre: Option<Handle>,
    linear_post: Option<Handle>,
    pub boot_us: u64,
}

impl OxideGuestInner {
    pub fn new(config: OxideGuestConfig) -> Self {
        Self {
            runtime: None,
            config,
            last_error: None,
            pak_handle: None,
            frame_handle: None,
            empty_array_handle: None,
            frame_keys: None,
            pui_slot: Rc::new(RefCell::new(PuiMountSlot::default())),
            pui_app: None,
            m5_ports: Rc::new(RefCell::new(M5PortState::default())),
            deferred_m5_fns: None,
            linear_cached: false,
            linear_steps: Vec::new(),
            linear_views: Vec::new(),
            linear_steps_buf: Vec::new(),
            linear_views_buf: Vec::new(),
            linear_step_mask: Rc::new(core::cell::Cell::new(u64::MAX)),
            linear_pre: None,
            linear_post: None,
            boot_us: 0,
        }
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn pui_counters(&self) -> PuiFrameCounters {
        self.pui_app
            .as_ref()
            .map_or_else(PuiFrameCounters::default, |app| app.counters)
    }

    pub fn is_pui_mounted(&self) -> bool {
        self.pui_app.is_some()
    }

    pub fn set_m5_bridge(&mut self, bridge: Box<dyn M5DeviceBridge>) {
        self.m5_ports.borrow_mut().bridge = Some(bridge);
    }

    pub fn memory_report(&self) -> Option<MemoryReport> {
        self.runtime.as_ref().map(Runtime::memory_report)
    }

    pub fn perceus_stats(&self) -> PerceusStats {
        self.runtime
            .as_ref()
            .map_or_else(PerceusStats::default, Runtime::perceus_stats)
    }

    pub fn reset_perceus_stats(&mut self) {
        if let Some(rt) = &mut self.runtime {
            rt.reset_perceus_stats();
        }
    }

    pub fn run_gc(&mut self) {
        if let Some(rt) = &mut self.runtime {
            rt.run_gc();
        }
    }

    fn record_throw(&mut self, thrown: Throw) -> RuntimeError {
        let msg = if let Some(rt) = &mut self.runtime {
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
        } else {
            String::from("JS exception")
        };
        if let Some(f) = self.config.log_fn {
            f(4, msg.as_bytes());
        }
        self.last_error = Some(msg);
        RuntimeError::Guest
    }

    fn record_heap(&mut self, err: HeapError) -> RuntimeError {
        let msg = format!("oxide heap error: {err}");
        if let Some(f) = self.config.log_fn {
            f(4, msg.as_bytes());
        }
        self.last_error = Some(msg);
        RuntimeError::Guest
    }
}

#[derive(Clone)]
pub struct OxideGuest {
    pub inner: Rc<RefCell<OxideGuestInner>>,
}

impl OxideGuest {
    pub fn new(config: OxideGuestConfig) -> Self {
        Self {
            inner: Rc::new(RefCell::new(OxideGuestInner::new(config))),
        }
    }
}

fn permitted(profile: BindingProfile, id: u16) -> bool {
    match profile {
        BindingProfile::Canonical => true,
        BindingProfile::Idf => IDF_OPS.contains(&id),
    }
}

#[inline]
fn define_key(
    cx: &mut NativeCx<'_>,
    object: ObjectId,
    key: PropertyKey,
    value: Value,
) -> Result<(), Throw> {
    let desc = PropertyDescriptor {
        value: Some(value),
        writable: Some(true),
        enumerable: Some(true),
        configurable: Some(true),
        ..PropertyDescriptor::default()
    };
    cx.define_own_property(object, key, &desc)?;
    Ok(())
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

fn set_elem(cx: &mut NativeCx<'_>, array: ObjectId, index: u32, value: Value) -> Result<(), Throw> {
    cx.scope(|s| {
        let arr = s.root_object(array);
        let val = s.root(value);
        let key = oxide_core::PropertyKey::index(index)
            .ok_or_else(|| throw_err(s.cx(), ErrorKind::Range, "index out of range"))?;
        let desc = PropertyDescriptor {
            value: Some(*val),
            writable: Some(true),
            enumerable: Some(true),
            configurable: Some(true),
            ..PropertyDescriptor::default()
        };
        s.cx().define_own_property(*arr, key, &desc)?;
        Ok(())
    })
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

fn to_i32_js(n: f64) -> i32 {
    if !n.is_finite() || n == 0.0 {
        return 0;
    }
    let truncated = if n < 0.0 {
        -(-n - (-n % 1.0))
    } else {
        n - (n % 1.0)
    };
    let two32 = 4294967296.0_f64;
    let rem = ((truncated % two32) + two32) % two32;
    if rem >= 2147483648.0 {
        (rem - two32) as i32
    } else {
        rem as i32
    }
}

fn to_u32_js(n: f64) -> u32 {
    to_i32_js(n) as u32
}

const INLINE_UTF8_CAP: usize = 128;

enum PreparedString {
    /// ASCII `OneByte` string rooted on the lexical `RootScope`: borrowed directly
    /// from `Heap` without copying or allocating.
    AsciiRef(Value),
    /// Non-ASCII Latin-1 `OneByte` string transcoded into a stack UTF-8 buffer.
    InlineUtf8 { len: u8, buf: [u8; INLINE_UTF8_CAP] },
    /// Two-byte or long non-ASCII string fallback.
    Owned(String),
}

fn prepare_string_arg<'id>(
    s: &mut oxide_core::RootScope<'_, '_, 'id>,
    value: Value,
    profile: BindingProfile,
    empty_invalid: bool,
) -> Result<PreparedString, Throw> {
    let str_val = s.cx().to_string(value)?;
    let rooted = s.root(str_val);
    let Some(repr) = s.cx().string_repr(*rooted) else {
        return Err(throw_err(s.cx(), ErrorKind::Internal, "expected string"));
    };
    if let Some(one_byte) = repr.as_one_byte() {
        if one_byte.is_ascii() {
            return Ok(PreparedString::AsciiRef(*rooted));
        }
        if one_byte.len() * 2 <= INLINE_UTF8_CAP {
            let mut buf = [0u8; INLINE_UTF8_CAP];
            let mut pos = 0usize;
            for &b in one_byte {
                if b < 0x80 {
                    buf[pos] = b;
                    pos += 1;
                } else {
                    buf[pos] = 0xC0 | (b >> 6);
                    buf[pos + 1] = 0x80 | (b & 0x3F);
                    pos += 2;
                }
            }
            return Ok(PreparedString::InlineUtf8 {
                len: pos as u8,
                buf,
            });
        }
        let mut out = String::with_capacity(one_byte.len() * 2);
        for &b in one_byte {
            out.push(b as char);
        }
        return Ok(PreparedString::Owned(out));
    }
    if profile == BindingProfile::Idf
        && !empty_invalid
        && repr.units().any(|u| (0xD800..=0xDFFF).contains(&u))
    {
        let mut has_lone = false;
        let mut iter = repr.units();
        while let Some(u) = iter.next() {
            if (0xD800..=0xDBFF).contains(&u) {
                match iter.next() {
                    Some(lo) if (0xDC00..=0xDFFF).contains(&lo) => {}
                    _ => {
                        has_lone = true;
                        break;
                    }
                }
            } else if (0xDC00..=0xDFFF).contains(&u) {
                has_lone = true;
                break;
            }
        }
        if has_lone {
            return Err(throw_err(s.cx(), ErrorKind::Internal, "invalid UTF-8"));
        }
    }
    let text = s.cx().string_lossy(*rooted).unwrap_or_default();
    Ok(PreparedString::Owned(text))
}

fn extract_byte_slice<'a>(
    cx: &'a NativeCx<'_>,
    value: Value,
    profile: BindingProfile,
) -> Result<&'a [u8], &'static str> {
    let Some(obj) = value.as_object() else {
        return Err("expected Uint8Array");
    };
    if let Some((kind, buffer, byte_offset, len_opt)) = cx.typed_array_view(obj) {
        if profile == BindingProfile::Idf && kind != ElementKind::Uint8 {
            return Err("expected Uint8Array");
        }
        let Some(elem_len) = len_opt else {
            return Err("detached or out-of-bounds typed array");
        };
        let byte_len = elem_len * kind.size();
        let Some(all) = cx.array_buffer_bytes(buffer) else {
            return Err("detached buffer");
        };
        return all
            .get(byte_offset..byte_offset + byte_len)
            .ok_or("invalid byte view");
    }
    if profile == BindingProfile::Idf {
        return Err("expected Uint8Array");
    }
    if let Some(all) = cx.array_buffer_bytes(obj) {
        return Ok(all);
    }
    if let Some((buffer, byte_offset, len_opt)) = cx.data_view_view(obj) {
        let Some(byte_len) = len_opt else {
            return Err("detached DataView");
        };
        let Some(all) = cx.array_buffer_bytes(buffer) else {
            return Err("detached buffer");
        };
        return all
            .get(byte_offset..byte_offset + byte_len)
            .ok_or("invalid byte view");
    }
    Err("expected ArrayBuffer or TypedArray")
}

enum PreparedArg {
    None,
    Integer(i64),
    Real(f64),
    Text(PreparedString),
    Bytes(Value),
}

fn invoke_op(
    cx: &mut NativeCx<'_>,
    call: NativeCall,
    ops: &OpContext,
    descriptor: &'static OpDescriptor,
    profile: BindingProfile,
) -> Result<Value, Throw> {
    let argc = call.argc();
    if profile == BindingProfile::Idf
        && ((descriptor.id == 16 && argc == 0) || (descriptor.id == 43 && argc < 3))
    {
        if argc > 1 {
            let v = call.arg(cx, 1);
            let _ = cx.to_number(v)?;
        }
        return if descriptor.id == 16 {
            Ok(Value::number(0.0))
        } else {
            let arr = cx.new_array_from(&[])?;
            Ok(Value::object(arr))
        };
    }

    let result = cx.scope(|s| -> Result<OpResult, Throw> {
        let mut prepared: [PreparedArg; 6] = [
            PreparedArg::None,
            PreparedArg::None,
            PreparedArg::None,
            PreparedArg::None,
            PreparedArg::None,
            PreparedArg::None,
        ];

        // Two-pass coercion matching PocketJS spec: numbers first, strings second, bytes last.
        for pass in 0..2 {
            for (index, arg) in descriptor.args.iter().enumerate() {
                if (arg.kind == ArgKind::String) != (pass == 1) || arg.kind == ArgKind::Bytes {
                    continue;
                }
                let missing = index >= argc;
                let value = if missing {
                    Value::UNDEFINED
                } else {
                    call.arg(s.cx(), index)
                };
                let optional = arg.optional && (missing || value.is_undefined());
                if missing
                    && !arg.optional
                    && !(profile == BindingProfile::Idf
                        && !matches!(arg.kind, ArgKind::String | ArgKind::Bytes))
                {
                    return Err(throw_err(s.cx(), ErrorKind::Type, "missing UI argument"));
                }
                prepared[index] = match arg.kind {
                    ArgKind::Bytes => PreparedArg::Bytes(value),
                    ArgKind::String => PreparedArg::Text(prepare_string_arg(
                        s,
                        value,
                        profile,
                        profile == BindingProfile::Idf && matches!(descriptor.id, 16 | 43),
                    )?),
                    ArgKind::Real => PreparedArg::Real(if optional || missing {
                        0.0
                    } else {
                        s.cx().to_number(value)?
                    }),
                    ArgKind::I32 => {
                        let n = if missing || optional {
                            0
                        } else if let Some(i) = value.as_int32() {
                            i
                        } else {
                            to_i32_js(s.cx().to_number(value)?)
                        };
                        PreparedArg::Integer(n as i64)
                    }
                    ArgKind::U32 => {
                        let n = if missing || optional {
                            0
                        } else if let Some(i) = value.as_int32() {
                            i as u32
                        } else {
                            to_u32_js(s.cx().to_number(value)?)
                        };
                        PreparedArg::Integer(n as i64)
                    }
                    ArgKind::Boolean => {
                        let n = if missing || optional {
                            0
                        } else if let Some(i) = value.as_int32() {
                            i
                        } else {
                            to_i32_js(s.cx().to_number(value)?)
                        };
                        PreparedArg::Integer(n as i64)
                    }
                    ArgKind::Nonnegative => {
                        let n = if missing || optional {
                            0u32
                        } else if profile == BindingProfile::Idf {
                            if let Some(i) = value.as_int32() {
                                i as u32
                            } else {
                                to_u32_js(s.cx().to_number(value)?)
                            }
                        } else {
                            let f = s.cx().to_number(value)?;
                            if f.is_nan() || f <= 0.0 {
                                0
                            } else if f >= u32::MAX as f64 {
                                u32::MAX
                            } else {
                                f as u32
                            }
                        };
                        PreparedArg::Integer(n as i64)
                    }
                };
            }
        }

        for (index, arg) in descriptor.args.iter().enumerate() {
            if arg.kind == ArgKind::Bytes {
                if index >= argc {
                    return Err(throw_err(
                        s.cx(),
                        ErrorKind::Type,
                        "missing UI bytes argument",
                    ));
                }
                prepared[index] = PreparedArg::Bytes(call.arg(s.cx(), index));
            }
        }

        // Borrow ASCII strings & TypedArray views directly from Heap with zero copies!
        let count = descriptor.args.len();
        let dispatch_res = {
            let cx_ref: &NativeCx<'_> = s.cx();
            let mut op_args = [OpArg::Integer(0); 6];
            let mut bad_bytes: Option<&'static str> = None;
            for i in 0..count {
                op_args[i] = match &prepared[i] {
                    PreparedArg::Integer(v) => OpArg::Integer(*v),
                    PreparedArg::Real(v) => OpArg::Real(*v),
                    PreparedArg::Text(PreparedString::AsciiRef(val)) => {
                        let slice = cx_ref
                            .string_repr(*val)
                            .and_then(|r| r.as_one_byte())
                            .unwrap_or(&[]);
                        OpArg::Bytes(slice)
                    }
                    PreparedArg::Text(PreparedString::InlineUtf8 { len, buf }) => {
                        OpArg::Bytes(&buf[..usize::from(*len)])
                    }
                    PreparedArg::Text(PreparedString::Owned(st)) => OpArg::Bytes(st.as_bytes()),
                    PreparedArg::Bytes(val) => match extract_byte_slice(cx_ref, *val, profile) {
                        Ok(slice) => OpArg::Bytes(slice),
                        Err(msg) => {
                            bad_bytes = Some(msg);
                            break;
                        }
                    },
                    PreparedArg::None => OpArg::Integer(0),
                };
            }
            if let Some(msg) = bad_bytes {
                Err(Err(msg))
            } else {
                Ok(ops.dispatch(descriptor.id, &op_args[..count]))
            }
        };
        match dispatch_res {
            Err(Err(msg)) => Err(throw_err(s.cx(), ErrorKind::Type, msg)),
            Err(Ok(())) => unreachable!(),
            Ok(Ok(r)) => Ok(r),
            Ok(Err(_)) => Err(throw_err(
                s.cx(),
                ErrorKind::Internal,
                "UI operation failed",
            )),
        }
    })?;

    match (descriptor.result, result) {
        (ResultKind::None, _)
        | (ResultKind::OptionalString | ResultKind::OptionalBytes, OpResult::None) => {
            Ok(Value::UNDEFINED)
        }
        (ResultKind::Boolean, OpResult::Integer(v)) => Ok(Value::bool(v != 0)),
        (ResultKind::Integer, OpResult::Integer(v)) => {
            if let Ok(i) = i32::try_from(v) {
                Ok(Value::int32(i))
            } else {
                Ok(Value::number(v as f64))
            }
        }
        (ResultKind::Real, OpResult::Real(v)) => Ok(Value::number(v)),
        (ResultKind::String | ResultKind::OptionalString, OpResult::Bytes(bytes)) => {
            let text = core::str::from_utf8(&bytes)
                .map_err(|_| throw_err(cx, ErrorKind::Internal, "invalid string result"))?;
            cx.new_string(text).map_err(|e| heap_throw(cx, e))
        }
        (ResultKind::U32Array, OpResult::Bytes(bytes)) => {
            if !bytes.len().is_multiple_of(4) {
                return Err(throw_err(cx, ErrorKind::Internal, "invalid array result"));
            }
            let vals: Vec<Value> = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&c| {
                    let v = u32::from_le_bytes(c);
                    if v <= i32::MAX as u32 {
                        Value::int32(v as i32)
                    } else {
                        Value::number(v as f64)
                    }
                })
                .collect();
            let arr = cx.new_array_from(&vals)?;
            Ok(Value::object(arr))
        }
        (ResultKind::Bytes | ResultKind::OptionalBytes, OpResult::Bytes(bytes)) => cx.scope(|s| {
            let buf = s.new_array_buffer(bytes.len())?;
            s.cx().array_buffer_write(*buf, 0, &bytes)?;
            Ok(buf.into())
        }),
        _ => Err(throw_err(cx, ErrorKind::Internal, "invalid UI result")),
    }
}

fn mount_console(cx: &mut NativeCx<'_>, log_fn: Option<fn(i32, &[u8])>) -> Result<(), Throw> {
    let global = cx.global_object();
    if cx.has_own_str(global, "console")? {
        return Ok(());
    }
    cx.scope(|s| {
        let console = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;
        let levels: [(&str, i32); 5] = [
            ("debug", 0),
            ("log", 1),
            ("info", 2),
            ("warn", 3),
            ("error", 4),
        ];
        for (name, level) in levels {
            let body: Rc<HostFn> = Rc::new(move |cx, call| {
                if let Some(f) = log_fn {
                    let mut line = String::new();
                    for i in 0..call.argc() {
                        if i > 0 {
                            line.push(' ');
                        }
                        let v = call.arg(cx, i);
                        let st = cx.to_string(v)?;
                        if let Some(text) = cx.string_lossy(st) {
                            line.push_str(&text);
                        }
                    }
                    f(level, line.as_bytes());
                }
                Ok(Value::UNDEFINED)
            });
            let func = s
                .cx()
                .new_host_function(name, 0, false, &[], body)
                .map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *console, name, Value::object(func))?;
        }
        define_data(s.cx(), global, "console", console.into())
    })
}

fn mount_ui(
    cx: &mut NativeCx<'_>,
    ops: OpContext,
    env: &GuestEnvironment<'_>,
    profile: BindingProfile,
    log_fn: Option<fn(i32, &[u8])>,
    step_mask: Rc<core::cell::Cell<u64>>,
    pui_slot: Rc<RefCell<PuiMountSlot>>,
    m5_ports: Rc<RefCell<M5PortState>>,
) -> Result<Option<Handle>, Throw> {
    mount_console(cx, log_fn)?;
    let global = cx.global_object();
    cx.scope(|s| {
        let ui = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;
        for descriptor in OP_DESCRIPTORS {
            if !permitted(profile, descriptor.id) || !ops.supports_op(descriptor.id) {
                continue;
            }
            let dispatcher = ops.clone();
            let destroy_slot = if descriptor.id == 2 {
                Some(Rc::clone(&pui_slot))
            } else {
                None
            };
            let body: Rc<HostFn> = Rc::new(move |cx, call| {
                if let Some(slot) = &destroy_slot {
                    let mut st = slot.borrow_mut();
                    st.destroy_burst_count = st.destroy_burst_count.saturating_add(1);
                }
                invoke_op(cx, call, &dispatcher, descriptor, profile)
            });
            // E3 (`implementation.md` §8.2): PocketJS UI host ops are pure leaf
            // operations that never retain arguments or re-enter JavaScript, so
            // calling `setText` with dynamic strings does not mark them shared.
            let func = s
                .cx()
                .new_host_function_non_retaining(
                    descriptor.name,
                    descriptor.args.len() as u32,
                    &[],
                    body,
                )
                .map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *ui, descriptor.name, Value::object(func))?;
        }

        // Perceus-UI Protocol v1 helpers (`__pui_mount`, `__buttons`, `flushCommands`,
        // `getNodeBounds`, `__pui_notifyPageChange`) and typed hardware ports (`__pui_ports`).
        pui::mount_pui_helpers(s.cx(), *ui, ops, pui_slot)?;
        ports::mount_pui_ports(s.cx(), *ui, m5_ports)?;

        let host_str = s.new_string(env.host).map_err(|e| heap_throw(s.cx(), e))?;
        define_data(s.cx(), *ui, "__host", *host_str)?;
        define_data(s.cx(), *ui, "__hostAbi", Value::int32(env.host_abi as i32))?;
        define_data(s.cx(), *ui, "__tickHz", Value::int32(env.tick_hz as i32))?;

        let viewport = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;
        define_data(s.cx(), *viewport, "w", Value::int32(env.viewport[0] as i32))?;
        define_data(s.cx(), *viewport, "h", Value::int32(env.viewport[1] as i32))?;
        define_data(s.cx(), *ui, "__viewport", viewport.into())?;

        if let Some(assets) = env.assets {
            let tex_raw = s
                .cx()
                .new_object_with_prototype(None)
                .map_err(|e| heap_throw(s.cx(), e))?;
            let textures = s.root_object(tex_raw);
            for item in &assets.textures {
                define_data(s.cx(), *textures, &item.name, Value::int32(item.handle))?;
            }
            let sp_raw = s
                .cx()
                .new_object_with_prototype(None)
                .map_err(|e| heap_throw(s.cx(), e))?;
            let sprites = s.root_object(sp_raw);
            for item in &assets.sprites {
                s.cx().scope(|sp_scope| {
                    let sp = sp_scope
                        .new_object()
                        .map_err(|e| heap_throw(sp_scope.cx(), e))?;
                    define_data(sp_scope.cx(), *sp, "handle", Value::int32(item.handle))?;
                    define_data(
                        sp_scope.cx(),
                        *sp,
                        "frames",
                        Value::int32(item.frames as i32),
                    )?;
                    define_data(
                        sp_scope.cx(),
                        *sp,
                        "cols",
                        Value::int32(item.columns as i32),
                    )?;
                    define_data(sp_scope.cx(), *sp, "step", Value::int32(item.step as i32))?;
                    define_data(sp_scope.cx(), *sprites, &item.name, sp.into())
                })?;
            }
            define_data(s.cx(), *ui, "__textures", textures.into())?;
            define_data(s.cx(), *ui, "__sprites", sprites.into())?;
        }

        if let Some(aux_vp) = env.auxiliary_viewport {
            let aux = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *aux, "root", Value::int32(env.auxiliary_root))?;
            define_data(s.cx(), *aux, "w", Value::int32(aux_vp[0] as i32))?;
            define_data(s.cx(), *aux, "h", Value::int32(aux_vp[1] as i32))?;
            define_data(s.cx(), *ui, "__auxiliarySurface", aux.into())?;
        }

        let mut pak_handle = None;
        if !env.pak.is_empty() {
            // SAFETY: PocketJS runtime guarantees `env.pak` storage remains valid and
            // unchanged through `Guest::shutdown()`, where we detach `__pak` before
            // the package is ever released (identical to pocket_guest_quickjs).
            let pak_static: &'static [u8] =
                unsafe { core::slice::from_raw_parts(env.pak.as_ptr(), env.pak.len()) };
            let pak_buf = s.new_static_array_buffer(pak_static)?;
            let val: Value = pak_buf.into();
            pak_handle = Some(s.hold(val));
            define_data(s.cx(), global, "__pak", val)?;
        }

        if env.sim_hz != 0 {
            define_data(s.cx(), global, "__simHz", Value::int32(env.sim_hz as i32))?;
        }

        let mount_linear_fn = s
            .cx()
            .new_host_function(
                "__mountLinear",
                5,
                false,
                &[],
                Rc::new(|cx, call| {
                    let init_state = call.arg(cx, 0);
                    let step_arg = call.arg(cx, 1);
                    let view_arg = call.arg(cx, 2);
                    let pre_arg = call.arg(cx, 3);
                    let post_arg = call.arg(cx, 4);
                    let global = cx.global_object();
                    define_data(cx, global, "__linearSteps", step_arg)?;
                    define_data(cx, global, "__linearViews", view_arg)?;
                    define_data(cx, global, "__linearPre", pre_arg)?;
                    define_data(cx, global, "__linearPost", post_arg)?;
                    cx.set_linear_state_cloned(init_state)
                        .map_err(|e| heap_throw(cx, e))?;
                    Ok(Value::UNDEFINED)
                }),
            )
            .map_err(|e| heap_throw(s.cx(), e))?;
        define_data(s.cx(), *ui, "__mountLinear", Value::object(mount_linear_fn))?;

        let mask_cell = step_mask;
        let set_mask_fn = s
            .cx()
            .new_host_function(
                "__setLinearMask",
                2,
                false,
                &[],
                Rc::new(move |cx, call| {
                    if call.argc() == 1 {
                        let raw = call.arg(cx, 0).as_int32().unwrap_or(-1) as u32;
                        mask_cell.set(u64::from(raw));
                    } else {
                        let hud_bits = (call.arg(cx, 0).as_int32().unwrap_or(7) as u32) & 0x7;
                        let win_bits =
                            (call.arg(cx, 1).as_int32().unwrap_or(0x7fff) as u32) & 0x7fff;
                        let mut m = hud_bits as u64;
                        let mut wb = win_bits;
                        while wb != 0 {
                            let k = wb.trailing_zeros();
                            m |= 0xf_u64 << (3 + k * 4);
                            wb &= wb - 1;
                        }
                        mask_cell.set(m);
                    }
                    Ok(Value::UNDEFINED)
                }),
            )
            .map_err(|e| heap_throw(s.cx(), e))?;
        define_data(s.cx(), *ui, "__setLinearMask", Value::object(set_mask_fn))?;

        define_data(s.cx(), global, "ui", ui.into())?;
        Ok(pak_handle)
    })
}

fn motion_value(
    cx: &mut NativeCx<'_>,
    keys: &FrameKeys,
    motion: Option<&MotionState>,
) -> Result<Value, Throw> {
    let Some(motion) = motion else {
        return Ok(Value::NULL);
    };
    cx.scope(|s| {
        let obj = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;
        define_key(
            s.cx(),
            *obj,
            keys.timestamp,
            Value::number(motion.timestamp as f64),
        )?;
        macro_rules! vec_field {
            ($field:ident, $prop:ident $(, $extra:ident => $ekey:ident)*) => {
                if let Some(v) = &motion.$field {
                    s.cx().scope(|es| {
                        let est = es.new_object().map_err(|e| heap_throw(es.cx(), e))?;
                        let mut stack_vals = [Value::UNDEFINED; 8];
                        let arr = if v.value.len() <= stack_vals.len() {
                            for (dst, &x) in stack_vals.iter_mut().zip(v.value.iter()) {
                                *dst = Value::number(x as f64);
                            }
                            es.new_array_from(&stack_vals[..v.value.len()])?
                        } else {
                            let vals: Vec<Value> =
                                v.value.iter().map(|&x| Value::number(x as f64)).collect();
                            es.new_array_from(&vals)?
                        };
                        define_key(es.cx(), *est, keys.value, arr.into())?;
                        define_key(es.cx(), *est, keys.quality, Value::int32(v.quality as i32))?;
                        $(define_key(es.cx(), *est, keys.$ekey, Value::int32(v.$extra as i32))?;)*
                        define_key(es.cx(), *obj, keys.$prop, est.into())
                    })?;
                }
            };
        }
        macro_rules! scalar_field {
            ($field:ident, $prop:ident) => {
                if let Some(v) = &motion.$field {
                    s.cx().scope(|es| {
                        let est = es.new_object().map_err(|e| heap_throw(es.cx(), e))?;
                        define_key(es.cx(), *est, keys.value, Value::number(v.value[0] as f64))?;
                        define_key(es.cx(), *est, keys.quality, Value::int32(v.quality as i32))?;
                        define_key(es.cx(), *obj, keys.$prop, est.into())
                    })?;
                }
            };
        }
        vec_field!(gravity_direction, gravity_direction);
        scalar_field!(inclination, inclination);
        vec_field!(linear_acceleration, linear_acceleration);
        vec_field!(rotation_rate, rotation_rate);
        vec_field!(orientation, orientation, reference_frame => reference_frame, epoch => epoch);
        scalar_field!(screen_rotation, screen_rotation);
        vec_field!(tilt, tilt);
        vec_field!(angles, angles, reference_frame => reference_frame, epoch => epoch);
        if let Some(v) = &motion.heading {
            s.cx().scope(|es| {
                let est = es.new_object().map_err(|e| heap_throw(es.cx(), e))?;
                define_key(es.cx(), *est, keys.value, Value::number(v.value[0] as f64))?;
                define_key(
                    es.cx(),
                    *est,
                    keys.accuracy,
                    Value::number(v.value[1] as f64),
                )?;
                define_key(es.cx(), *est, keys.quality, Value::int32(v.quality as i32))?;
                define_key(
                    es.cx(),
                    *est,
                    keys.reference_frame,
                    Value::int32(v.reference_frame as i32),
                )?;
                define_key(es.cx(), *obj, keys.heading, est.into())
            })?;
        }
        Ok(obj.into())
    })
}

#[inline]
fn u32_value(v: u32) -> Value {
    if v <= i32::MAX as u32 {
        Value::int32(v as i32)
    } else {
        Value::number(v as f64)
    }
}

fn array_or_empty<'id, T: Copy>(
    s: &mut oxide_core::RootScope<'_, '_, 'id>,
    empty_arr: Value,
    items: &[T],
    mut map: impl FnMut(T) -> Value,
) -> Result<oxide_core::Rooted<'id, Value>, Throw> {
    if items.is_empty() {
        return Ok(s.root(empty_arr));
    }
    if items.len() <= 16 {
        let mut buf = [Value::UNDEFINED; 16];
        for (dst, &item) in buf.iter_mut().zip(items.iter()) {
            *dst = map(item);
        }
        let arr = s.new_array_from(&buf[..items.len()])?;
        Ok(arr.as_value())
    } else {
        let vals: Vec<Value> = items.iter().map(|&item| map(item)).collect();
        let arr = s.new_array_from(&vals)?;
        Ok(arr.as_value())
    }
}

fn call_frame(
    cx: &mut NativeCx<'_>,
    frame_fn: Value,
    empty_arr: Value,
    keys: &FrameKeys,
    frame: &GuestFrame<'_>,
) -> Result<(), Throw> {
    cx.scope(|s| {
        let f_fn = s.root(frame_fn);
        let empty_root = s.root(empty_arr);
        let touches = array_or_empty(s, *empty_root, frame.touches, u32_value)?;
        let hits = array_or_empty(s, *empty_root, frame.hits, Value::int32)?;
        let surfaces = array_or_empty(s, *empty_root, frame.touch_surfaces, |v| {
            Value::int32(v as i32)
        })?;

        let deltas = if frame.axis_deltas.is_empty() {
            empty_root
        } else {
            let arr = s.new_array_from(&[])?;
            for (i, d) in frame.axis_deltas.iter().enumerate() {
                s.cx().scope(|es| {
                    let entry = es.new_object().map_err(|e| heap_throw(es.cx(), e))?;
                    define_key(es.cx(), *entry, keys.axis, Value::int32(d.id as i32))?;
                    define_key(es.cx(), *entry, keys.delta, Value::int32(d.delta))?;
                    set_elem(es.cx(), *arr, i as u32, entry.into())
                })?;
            }
            arr.as_value()
        };

        let motion_raw = motion_value(s.cx(), keys, frame.motion)?;
        let motion = s.root(motion_raw);

        let text = if frame.text.is_empty() {
            empty_root
        } else {
            let arr = s.new_array_from(&[])?;
            let mut count = 0u32;
            for event in frame.text.iter() {
                let (kind, payload, start, end, repeat) = match event {
                    TextEvent::Key {
                        key,
                        pressed,
                        repeat,
                    } => (
                        if *pressed {
                            POCKET_TEXT_KEY_DOWN
                        } else {
                            POCKET_TEXT_KEY_UP
                        },
                        key.as_str(),
                        0,
                        0,
                        *repeat,
                    ),
                    TextEvent::Commit(payload) => {
                        (POCKET_TEXT_COMMIT, payload.as_str(), 0, 0, false)
                    }
                    TextEvent::Composition {
                        text,
                        selection_start,
                        selection_end,
                    } => (
                        POCKET_TEXT_COMPOSITION,
                        text.as_str(),
                        *selection_start,
                        *selection_end,
                        false,
                    ),
                    TextEvent::CompositionEnd => (POCKET_TEXT_COMPOSITION_END, "", 0, 0, false),
                    _ => continue,
                };
                s.cx().scope(|es| {
                    let entry = es.new_object().map_err(|e| heap_throw(es.cx(), e))?;
                    define_key(es.cx(), *entry, keys.kind, Value::int32(kind as i32))?;
                    let txt_val = es.new_string(payload).map_err(|e| heap_throw(es.cx(), e))?;
                    define_key(es.cx(), *entry, keys.text, *txt_val)?;
                    define_key(
                        es.cx(),
                        *entry,
                        keys.selection_start,
                        Value::int32(start as i32),
                    )?;
                    define_key(
                        es.cx(),
                        *entry,
                        keys.selection_end,
                        Value::int32(end as i32),
                    )?;
                    define_key(es.cx(), *entry, keys.repeat, Value::bool(repeat))?;
                    set_elem(es.cx(), *arr, count, entry.into())
                })?;
                count += 1;
            }
            arr.as_value()
        };

        let pointer = match frame.pointer {
            Some(p) => {
                let ptr_val = s.cx().scope(|es| -> Result<Value, Throw> {
                    let entry = es.new_object().map_err(|e| heap_throw(es.cx(), e))?;
                    define_key(
                        es.cx(),
                        *entry,
                        keys.surface,
                        Value::int32(p.surface as i32),
                    )?;
                    define_key(es.cx(), *entry, keys.x, Value::number(p.x as f64))?;
                    define_key(es.cx(), *entry, keys.y, Value::number(p.y as f64))?;
                    define_key(
                        es.cx(),
                        *entry,
                        keys.buttons,
                        Value::int32(p.buttons as i32),
                    )?;
                    define_key(
                        es.cx(),
                        *entry,
                        keys.scroll_x,
                        Value::number(frame.scroll[0] as f64),
                    )?;
                    define_key(
                        es.cx(),
                        *entry,
                        keys.scroll_y,
                        Value::number(frame.scroll[1] as f64),
                    )?;
                    Ok(entry.into())
                })?;
                s.root(ptr_val)
            }
            None => s.root(Value::NULL),
        };

        let positions = array_or_empty(s, *empty_root, frame.touch_positions, |v| {
            Value::number(v as f64)
        })?;

        let buttons = u32_value(frame.buttons);
        let analog = u32_value(frame.analog);
        let right_analog = u32_value(frame.right_analog);

        let argv = [
            buttons,
            analog,
            *touches,
            *hits,
            *surfaces,
            right_analog,
            *deltas,
            *motion,
            *text,
            *pointer,
            *positions,
        ];
        s.cx().call(*f_fn, Value::UNDEFINED, &argv)?;
        Ok(())
    })
}

fn collect_fn_list(cx: &mut NativeCx<'_>, val: Value, out: &mut Vec<Handle>) -> Result<(), Throw> {
    if val.is_undefined() || val.is_null() {
        return Ok(());
    }
    if cx.is_array(val)? {
        let Some(arr) = val.as_object() else {
            return Ok(());
        };
        let len_key = cx.key_latin1(b"length").map_err(|e| heap_throw(cx, e))?;
        let len_val = cx.get(arr, len_key, val)?;
        let len = cx.to_number(len_val)? as u32;
        for i in 0..len {
            let Some(idx_key) = PropertyKey::index(i) else {
                break;
            };
            let item = cx.get(arr, idx_key, val)?;
            if cx.is_callable(item) {
                out.push(cx.hold(item));
            }
        }
    } else if cx.is_callable(val) {
        out.push(cx.hold(val));
    }
    Ok(())
}

fn cache_linear_handles(inner: &mut OxideGuestInner) -> Result<(), Throw> {
    if inner.linear_cached {
        return Ok(());
    }
    let mut steps = Vec::new();
    let mut views = Vec::new();
    let mut pre = None;
    let mut post = None;
    {
        let Some(rt) = inner.runtime.as_mut() else {
            return Ok(());
        };
        let mut cx = rt.native_cx();
        let global = cx.global_object();
        let get_global = |cx: &mut NativeCx<'_>, name: &[u8]| -> Result<Value, Throw> {
            let key = cx.key_latin1(name).map_err(|e| heap_throw(cx, e))?;
            cx.get(global, key, Value::object(global))
        };
        let step_val = get_global(&mut cx, b"__linearSteps")?;
        collect_fn_list(&mut cx, step_val, &mut steps)?;
        let view_val = get_global(&mut cx, b"__linearViews")?;
        collect_fn_list(&mut cx, view_val, &mut views)?;
        let pre_val = get_global(&mut cx, b"__linearPre")?;
        if cx.is_callable(pre_val) {
            pre = Some(cx.hold(pre_val));
        }
        let post_val = get_global(&mut cx, b"__linearPost")?;
        if cx.is_callable(post_val) {
            post = Some(cx.hold(post_val));
        }
    }
    inner.linear_steps = steps;
    inner.linear_views = views;
    inner.linear_pre = pre;
    inner.linear_post = post;
    inner.linear_cached = true;
    Ok(())
}

fn call_linear_frame(
    cx: &mut NativeCx<'_>,
    pre_fn: Option<Value>,
    step_fns: &[Value],
    step_mask: &core::cell::Cell<u64>,
    view_fns: &[Value],
    post_fn: Option<Value>,
    frame: &GuestFrame<'_>,
) -> Result<(), Throw> {
    const WIDE_MARKER: u32 = 0x8000_0000;
    const CANCEL_MARKER: u32 = 0x4000_0000;

    let buttons = u32_value(frame.buttons);

    let mut touch_state: i32 = 0;
    let mut touch_id: i32 = 0;
    let mut touch_x: f64 = 0.0;
    let mut touch_y: f64 = 0.0;
    let mut touch_hit: i32 = 0;

    for (idx, &word) in frame.touches.iter().take(16).enumerate() {
        let surf = frame.touch_surfaces.get(idx).copied().unwrap_or(0);
        if surf != 0 {
            continue;
        }
        let wide = (word & WIDE_MARKER) != 0;
        let bits = if wide { 10 } else { 9 };
        let mask = (1u32 << bits) - 1;
        let id = ((word >> (bits * 2)) & 0xff) as i32;
        if (word & CANCEL_MARKER) != 0 {
            touch_state = 2;
            touch_id = id;
            break;
        }
        let px = frame.touch_positions.get(idx * 2).copied();
        let py = frame.touch_positions.get(idx * 2 + 1).copied();
        let (x, y) = match (px, py) {
            (Some(ex), Some(ey)) if ex.is_finite() && ey.is_finite() => (ex as f64, ey as f64),
            _ => ((word & mask) as f64, ((word >> bits) & mask) as f64),
        };
        touch_state = 1;
        touch_id = id;
        touch_x = x;
        touch_y = y;
        touch_hit = frame.hits.get(idx).copied().unwrap_or(0);
        break;
    }

    let argv = [
        buttons,
        Value::int32(touch_state),
        Value::int32(touch_id),
        Value::number(touch_x),
        Value::number(touch_y),
        Value::int32(touch_hit),
    ];

    if let Some(pre) = pre_fn {
        cx.call(pre, Value::UNDEFINED, &argv)?;
    }

    if !step_fns.is_empty() {
        let mut state = cx.take_linear_state();
        for (idx, &step_fn) in step_fns.iter().enumerate() {
            if idx < 64 && (step_mask.get() & (1u64 << idx)) == 0 {
                continue;
            }
            let rest: &[Value] = if idx == 0 && pre_fn.is_none() {
                &argv
            } else {
                &[]
            };
            state = cx.call_linear(step_fn, Value::UNDEFINED, state, rest)?;
        }
        cx.set_linear_state(state);
    }

    for &view_fn in view_fns {
        let state = cx.linear_state();
        cx.call_borrow(view_fn, Value::UNDEFINED, state)?;
    }

    if let Some(post) = post_fn {
        cx.call(post, Value::UNDEFINED, &[])?;
    }

    Ok(())
}

fn verify_oxbc_fingerprint(inner: &mut OxideGuestInner, bytes: &[u8]) -> Result<(), RuntimeError> {
    let expected = engine_fingerprint();
    let actual = match image::peek_image_fingerprint(bytes) {
        Ok(fp) => fp,
        Err(e) => {
            let msg = format!("OXBC header rejected before load: {e}");
            if let Some(f) = inner.config.log_fn {
                f(4, msg.as_bytes());
            }
            inner.last_error = Some(msg);
            return Err(RuntimeError::Guest);
        }
    };
    if actual != expected {
        let msg = format!(
            "OXBC engine fingerprint mismatch: image={}, device={}",
            hex_prefix8(&actual),
            hex_prefix8(&expected)
        );
        if let Some(f) = inner.config.log_fn {
            f(4, msg.as_bytes());
        }
        inner.last_error = Some(msg);
        return Err(RuntimeError::UnsupportedOperation);
    }
    Ok(())
}

fn eval_oxbc(inner: &mut OxideGuestInner, bytes: &[u8]) -> Result<(), RuntimeError> {
    verify_oxbc_fingerprint(inner, bytes)?;
    let t0 = inner.config.monotonic_ns.map_or(0, |f| f());
    let run_res = {
        let rt = inner.runtime.as_mut().ok_or(RuntimeError::Guest)?;
        match rt.run_image(bytes) {
            Ok(outcome) => outcome,
            Err(LoadError::Heap(e)) => return Err(inner.record_heap(e)),
            Err(LoadError::Rejected(e)) => {
                let msg = format!("OXBC decode error: {e}");
                if let Some(f) = inner.config.log_fn {
                    f(4, msg.as_bytes());
                }
                inner.last_error = Some(msg);
                return Err(RuntimeError::Guest);
            }
        }
    };
    if let Err(thrown) = run_res {
        return Err(inner.record_throw(thrown));
    }
    let jobs_res = {
        let rt = inner.runtime.as_mut().ok_or(RuntimeError::Guest)?;
        rt.run_jobs()
    };
    if let Err(thrown) = jobs_res {
        return Err(inner.record_throw(thrown));
    }

    // If the evaluated image registered a Protocol v1 application via
    // `ui.__pui_mount(app)`, execute the Protocol v1 mount sequence immediately
    // (`init -> set_linear_state_cloned -> view -> checkpoint -> post -> run_jobs`)
    // and switch the heap to manual GC policy (`implementation.md` §7.1 & §8.2).
    let manual_gc = inner.config.manual_gc;
    let pui_slot = Rc::clone(&inner.pui_slot);
    let mount_res = {
        let rt = inner.runtime.as_mut().ok_or(RuntimeError::Guest)?;
        pui::try_mount_pui_app(rt, &pui_slot, manual_gc)
    };
    match mount_res {
        Ok(Some(app)) => {
            inner.pui_app = Some(app);
        }
        Ok(None) => {}
        Err(msg) => {
            if let Some(f) = inner.config.log_fn {
                f(4, msg.as_bytes());
            }
            inner.last_error = Some(msg);
            return Err(RuntimeError::Guest);
        }
    }

    let t1 = inner.config.monotonic_ns.map_or(0, |f| f());
    inner.boot_us = (t1.saturating_sub(t0)) / 1000;
    Ok(())
}

fn install_m5_object_on_runtime(
    rt: &mut Runtime,
    sync_fn: Rc<HostFn>,
    request_fn: Rc<HostFn>,
    textures_fn: Rc<HostFn>,
) -> Result<(), Throw> {
    rt.scope(|s| {
        let global = s.global_object();
        let m5 = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;
        let f_sync = s
            .cx()
            .new_host_function("sync", 4, false, &[], sync_fn)
            .map_err(|e| heap_throw(s.cx(), e))?;
        define_data(s.cx(), *m5, "sync", Value::object(f_sync))?;
        let f_req = s
            .cx()
            .new_host_function("request", 1, false, &[], request_fn)
            .map_err(|e| heap_throw(s.cx(), e))?;
        define_data(s.cx(), *m5, "request", Value::object(f_req))?;
        let f_tex = s
            .cx()
            .new_host_function("textures", 1, false, &[], textures_fn)
            .map_err(|e| heap_throw(s.cx(), e))?;
        define_data(s.cx(), *m5, "textures", Value::object(f_tex))?;
        let mode = s.new_string("js").map_err(|e| heap_throw(s.cx(), e))?;
        define_data(s.cx(), *m5, "mode", *mode)?;
        define_data(s.cx(), global, "m5", m5.into())
    })
}

impl Guest for OxideGuest {
    fn initialize(
        &mut self,
        ops: OpContext,
        environment: &GuestEnvironment<'_>,
    ) -> Result<(), RuntimeError> {
        let mut inner = self.inner.borrow_mut();
        if environment.host_abi != BINDING_GENERATION {
            inner.last_error = Some(format!(
                "Unsupported UI binding generation; expected {BINDING_GENERATION}"
            ));
            return Err(RuntimeError::Guest);
        }
        inner.pak_handle = None;
        inner.frame_handle = None;
        inner.empty_array_handle = None;
        inner.frame_keys = None;
        inner.pui_app = None;
        *inner.pui_slot.borrow_mut() = PuiMountSlot::default();
        inner.linear_cached = false;
        inner.linear_steps.clear();
        inner.linear_views.clear();
        inner.linear_steps_buf.clear();
        inner.linear_views_buf.clear();
        inner.linear_step_mask.set(u64::MAX);
        inner.linear_pre = None;
        inner.linear_post = None;
        inner.runtime = None;
        inner.last_error = None;

        let cfg = inner.config;
        let mut opts = if cfg.low_memory {
            RuntimeOptions::low_memory()
        } else {
            RuntimeOptions::default()
        };
        if cfg.heap_limit != 0 {
            opts.heap.max_bytes = cfg.heap_limit;
        } else if environment.heap_limit != 0 {
            opts.heap.max_bytes = environment.heap_limit;
        }
        if cfg.min_heap != 0 {
            opts.min_heap = cfg.min_heap;
        }
        if cfg.gc_growth > 0.0 {
            opts.growth = cfg.gc_growth;
        }
        if cfg.compact_frag_pct != 0 {
            opts.compact_fragmentation_pct = cfg.compact_frag_pct;
        }
        if cfg.stack_limit != 0 {
            opts.stack_limit = cfg.stack_limit;
        }

        let host = Box::new(OxideHost {
            monotonic_ns: cfg.monotonic_ns,
            log_fn: cfg.log_fn,
        });
        let mut rt = match Runtime::with_host(opts, host) {
            Ok(rt) => rt,
            Err(e) => return Err(inner.record_heap(e)),
        };
        if cfg.native_stack_budget != 0 {
            rt.set_native_stack_budget(cfg.native_stack_budget);
        }

        let keys = {
            let mut cx = rt.native_cx();
            match FrameKeys::pin_all(&mut cx) {
                Ok(k) => k,
                Err(e) => return Err(inner.record_heap(e)),
            }
        };

        // Perform an initial hardware bridge poll before mounting so boot-time
        // `m5.rtc.read` / `data.fs.readText` / `m5.power` already see live values.
        let _ = inner.m5_ports.borrow_mut().poll_bridge();

        let mask_clone = inner.linear_step_mask.clone();
        let pui_slot_clone = Rc::clone(&inner.pui_slot);
        let m5_ports_clone = Rc::clone(&inner.m5_ports);
        let init_res = {
            let mut cx = rt.native_cx();
            mount_ui(
                &mut cx,
                ops,
                environment,
                cfg.profile,
                cfg.log_fn,
                mask_clone,
                pui_slot_clone,
                m5_ports_clone,
            )
            .and_then(|pak_handle| {
                cx.scope(|s| {
                    let empty = s.new_array_from(&[])?;
                    let ro_len = PropertyDescriptor {
                        value: Some(Value::int32(0)),
                        writable: Some(false),
                        enumerable: Some(false),
                        configurable: Some(false),
                        ..PropertyDescriptor::default()
                    };
                    s.define_own_str(*empty, "length", &ro_len)?;
                    s.cx().prevent_extensions(*empty)?;
                    let empty_h = s.hold(empty.into());
                    Ok((pak_handle, empty_h))
                })
            })
        };

        let deferred_m5 = inner.deferred_m5_fns.clone();
        let m5_res = if init_res.is_ok() {
            if let Some((sync_fn, req_fn, tex_fn)) = deferred_m5 {
                install_m5_object_on_runtime(&mut rt, sync_fn, req_fn, tex_fn)
            } else {
                Ok(())
            }
        } else {
            Ok(())
        };

        inner.runtime = Some(rt);
        inner.frame_keys = Some(keys);
        match (init_res, m5_res) {
            (Ok((pak_handle, empty_h)), Ok(())) => {
                inner.pak_handle = pak_handle;
                inner.empty_array_handle = Some(empty_h);
                Ok(())
            }
            (Err(thrown), _) | (_, Err(thrown)) => Err(inner.record_throw(thrown)),
        }
    }

    fn evaluate(&mut self, code: &[u8]) -> Result<(), RuntimeError> {
        let mut inner = self.inner.borrow_mut();
        if image::has_magic(code) {
            return eval_oxbc(&mut inner, code);
        }
        inner.last_error = Some(String::from(
            "quickjs-oxide-core runtime requires precompiled OXBC bytecode",
        ));
        Err(RuntimeError::UnsupportedOperation)
    }

    fn evaluate_bytecode(&mut self, envelope: &[u8]) -> Result<(), RuntimeError> {
        let mut inner = self.inner.borrow_mut();
        let payload = if image::has_magic(envelope) {
            envelope
        } else {
            match pocket_package::bytecode::parse(envelope) {
                Ok(env) => {
                    let expected_fp = engine_fingerprint();
                    if env.engine_abi != expected_fp
                        && env.engine_abi != OXIDE_ENGINE_ABI_V4_SHA256
                    {
                        let msg = format!(
                            "QJBC engine ABI fingerprint mismatch: envelope={}, expected={} (or OXBC v4 ABI {})",
                            hex_prefix8(&env.engine_abi),
                            hex_prefix8(&expected_fp),
                            hex_prefix8(&OXIDE_ENGINE_ABI_V4_SHA256),
                        );
                        if let Some(f) = inner.config.log_fn {
                            f(4, msg.as_bytes());
                        }
                        inner.last_error = Some(msg);
                        return Err(RuntimeError::UnsupportedOperation);
                    }
                    if !image::has_magic(env.bytecode) {
                        let msg = String::from("QJBC payload is not an OXBC bytecode image");
                        if let Some(f) = inner.config.log_fn {
                            f(4, msg.as_bytes());
                        }
                        inner.last_error = Some(msg);
                        return Err(RuntimeError::UnsupportedOperation);
                    }
                    env.bytecode
                }
                Err(_) => {
                    let msg = String::from("invalid QJBC bytecode envelope");
                    if let Some(f) = inner.config.log_fn {
                        f(4, msg.as_bytes());
                    }
                    inner.last_error = Some(msg);
                    return Err(RuntimeError::UnsupportedOperation);
                }
            }
        };
        eval_oxbc(&mut inner, payload)
    }

    fn frame(&mut self, frame: &GuestFrame<'_>) -> Result<(), RuntimeError> {
        let mut inner = self.inner.borrow_mut();

        // Protocol v1 path (`ui.__pui_mount`, `implementation.md` §7–§8).
        if inner.pui_app.is_some() {
            let dev_atomic = inner.config.dev_atomic_mode;
            let manual_gc = inner.config.manual_gc;
            let log_fn = inner.config.log_fn;
            let OxideGuestInner {
                runtime,
                pui_app,
                pui_slot,
                m5_ports,
                last_error,
                ..
            } = &mut *inner;
            let rt = runtime.as_mut().ok_or(RuntimeError::Guest)?;
            let app = pui_app.as_mut().expect("checked");
            if let Err(msg) = pui::drive_pui_frame(
                rt, app, pui_slot, m5_ports, frame, dev_atomic, manual_gc, log_fn,
            ) {
                if let Some(f) = log_fn {
                    f(4, msg.as_bytes());
                }
                *last_error = Some(msg);
                return Err(RuntimeError::Guest);
            }
            return Ok(());
        }

        // Legacy `ui.__mountLinear` fallback path.
        if inner
            .runtime
            .as_ref()
            .is_some_and(Runtime::has_linear_state)
        {
            if !inner.linear_cached
                && let Err(thrown) = cache_linear_handles(&mut inner)
            {
                return Err(inner.record_throw(thrown));
            }
            let OxideGuestInner {
                runtime,
                linear_steps,
                linear_views,
                linear_steps_buf,
                linear_views_buf,
                linear_step_mask,
                linear_pre,
                linear_post,
                ..
            } = &mut *inner;
            let rt = runtime.as_mut().ok_or(RuntimeError::Guest)?;
            let pre_fn = linear_pre.map(|h| rt.held(h));
            let post_fn = linear_post.map(|h| rt.held(h));
            linear_steps_buf.clear();
            for &h in linear_steps.iter() {
                linear_steps_buf.push(rt.held(h));
            }
            linear_views_buf.clear();
            for &h in linear_views.iter() {
                linear_views_buf.push(rt.held(h));
            }
            let call_res = {
                let mut cx = rt.native_cx();
                call_linear_frame(
                    &mut cx,
                    pre_fn,
                    linear_steps_buf,
                    linear_step_mask,
                    linear_views_buf,
                    post_fn,
                    frame,
                )
            };
            if let Err(thrown) = call_res {
                return Err(inner.record_throw(thrown));
            }
            return self.collect_inner(&mut inner);
        }

        let keys = inner.frame_keys.ok_or(RuntimeError::Guest)?;
        let empty_h = inner.empty_array_handle.ok_or(RuntimeError::Guest)?;
        let cached = inner.frame_handle;
        let (frame_fn, empty_arr) = {
            let rt = inner.runtime.as_mut().ok_or(RuntimeError::Guest)?;
            let empty_arr = rt.held(empty_h);
            let frame_fn = if let Some(h) = cached {
                rt.held(h)
            } else {
                let global = rt.global_object();
                match rt.get(global, keys.frame, Value::object(global)) {
                    Ok(val) if val.is_undefined() => return self.collect_inner(&mut inner),
                    Ok(val) => {
                        let h = rt.hold(val);
                        inner.frame_handle = Some(h);
                        val
                    }
                    Err(thrown) => return Err(inner.record_throw(thrown)),
                }
            };
            (frame_fn, empty_arr)
        };

        let call_res = {
            let rt = inner.runtime.as_mut().ok_or(RuntimeError::Guest)?;
            let mut cx = rt.native_cx();
            call_frame(&mut cx, frame_fn, empty_arr, &keys, frame)
        };
        if let Err(thrown) = call_res {
            return Err(inner.record_throw(thrown));
        }
        self.collect_inner(&mut inner)
    }

    fn collect(&mut self) -> Result<(), RuntimeError> {
        let mut inner = self.inner.borrow_mut();
        if inner.pui_app.is_some() {
            // Protocol v1 drains jobs inside active frames and skips JS on idle frames.
            return Ok(());
        }
        self.collect_inner(&mut inner)
    }

    fn shutdown(&mut self) {
        let mut inner = self.inner.borrow_mut();
        let pak_h = inner.pak_handle.take();
        let frame_h = inner.frame_handle.take();
        let empty_h = inner.empty_array_handle.take();
        let mut pui_app = inner.pui_app.take();
        let pui_slot_h = inner.pui_slot.borrow_mut().app_handle.take();
        *inner.pui_slot.borrow_mut() = PuiMountSlot::default();
        let step_hs = core::mem::take(&mut inner.linear_steps);
        let view_hs = core::mem::take(&mut inner.linear_views);
        let pre_h = inner.linear_pre.take();
        let post_h = inner.linear_post.take();
        inner.linear_cached = false;
        inner.frame_keys = None;
        let m5_ports = Rc::clone(&inner.m5_ports);
        if let Some(rt) = &mut inner.runtime {
            m5_ports.borrow_mut().release_handles(rt);
            let _ = rt.take_linear_state();
            if let Some(app) = &mut pui_app {
                app.release_handles(rt);
            } else if let Some(h) = pui_slot_h {
                rt.release(h);
            }
            if let Some(h) = pak_h {
                let val = rt.held(h);
                let _ = rt.detach_array_buffer(val);
                rt.release(h);
            }
            if let Some(h) = frame_h {
                rt.release(h);
            }
            if let Some(h) = empty_h {
                rt.release(h);
            }
            for h in step_hs {
                rt.release(h);
            }
            for h in view_hs {
                rt.release(h);
            }
            if let Some(h) = pre_h {
                rt.release(h);
            }
            if let Some(h) = post_h {
                rt.release(h);
            }
        }
        inner.runtime = None;
    }
}

impl OxideGuest {
    fn collect_inner(&self, inner: &mut OxideGuestInner) -> Result<(), RuntimeError> {
        let res = {
            let rt = inner.runtime.as_mut().ok_or(RuntimeError::Guest)?;
            rt.run_jobs()
        };
        if let Err(thrown) = res {
            return Err(inner.record_throw(thrown));
        }
        Ok(())
    }

    /// Attach a typed hardware bridge for `ui.__pui_ports` (`m5.buzzer`,
    /// `m5.vibe`, `m5.imu`, `m5.rtc`, `m5.power`, `data.fs`). May be called
    /// either before or after `Guest::initialize`.
    pub fn set_m5_bridge(&self, bridge: Box<dyn M5DeviceBridge>) {
        self.inner.borrow_mut().set_m5_bridge(bridge);
    }

    /// Evaluate an additional precompiled OXBC image inside the live runtime
    /// (for hot-loaded plugins / motion modules). Verifies the engine ABI
    /// fingerprint and runs microtasks without modifying boot stats or PUI mount.
    pub fn eval_oxbc_module(&self, bytes: &[u8]) -> Result<(), RuntimeError> {
        let mut inner = self.inner.borrow_mut();
        verify_oxbc_fingerprint(&mut inner, bytes)?;
        let run_res = {
            let rt = inner.runtime.as_mut().ok_or(RuntimeError::Guest)?;
            match rt.run_image(bytes) {
                Ok(outcome) => outcome,
                Err(LoadError::Heap(e)) => return Err(inner.record_heap(e)),
                Err(LoadError::Rejected(e)) => {
                    let msg = format!("OXBC module decode error: {e}");
                    if let Some(f) = inner.config.log_fn {
                        f(4, msg.as_bytes());
                    }
                    inner.last_error = Some(msg);
                    return Err(RuntimeError::Guest);
                }
            }
        };
        if let Err(thrown) = run_res {
            return Err(inner.record_throw(thrown));
        }
        let jobs_res = {
            let rt = inner.runtime.as_mut().ok_or(RuntimeError::Guest)?;
            rt.run_jobs()
        };
        if let Err(thrown) = jobs_res {
            return Err(inner.record_throw(thrown));
        }
        Ok(())
    }
}

/// Helper to install `globalThis.m5` namespace on an `OxideGuest`.
/// May be called either before `Guest::initialize` (deferred until init) or
/// after boot (installed immediately onto the live runtime).
pub fn install_m5_namespace(
    guest: &OxideGuest,
    sync_fn: Rc<HostFn>,
    request_fn: Rc<HostFn>,
    textures_fn: Rc<HostFn>,
) -> Result<(), RuntimeError> {
    let mut inner = guest.inner.borrow_mut();
    inner.deferred_m5_fns = Some((
        Rc::clone(&sync_fn),
        Rc::clone(&request_fn),
        Rc::clone(&textures_fn),
    ));
    let res = if let Some(rt) = inner.runtime.as_mut() {
        install_m5_object_on_runtime(rt, sync_fn, request_fn, textures_fn)
    } else {
        Ok(())
    };
    if let Err(thrown) = res {
        return Err(inner.record_throw(thrown));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
