use alloc::{borrow::ToOwned, boxed::Box, rc::Rc, string::String, vec, vec::Vec};
use core::cell::RefCell;

use oxide_core::ui_host::{
    CMD_CREATE_NODE, CMD_INSERT_BEFORE, CMD_SET_PROP_INT, CMD_SET_TEXT_UTF8, PRE_FLAG_CHECKPOINT,
    PRE_FLAG_STEP, PRE_FLAG_VIEW,
};
use oxide_core::vm::native::HostFn;
use oxide_core::{ErrorKind, PropertyDescriptor, Throw, Value};
use pocket_package::bytecode as qjbc;
use pocket_runtime::generated_ops::BINDING_GENERATION;
use pocket_runtime::{Guest, GuestEnvironment, GuestFrame, OpContext, RuntimeError};
use pocketjs_core::Ui;

use crate::{
    BindingProfile, BridgeValue, M5DeviceBridge, OXIDE_ENGINE_ABI_V4_SHA256, OxideGuest,
    OxideGuestConfig, engine_fingerprint, pui,
};

fn test_env<'a>() -> GuestEnvironment<'a> {
    GuestEnvironment {
        host: "test",
        host_abi: BINDING_GENERATION,
        viewport: [466, 466],
        raster_density: 1,
        tick_hz: 60,
        sim_hz: 0,
        heap_limit: 2 * 1024 * 1024,
        pak: &[],
        assets: None,
        auxiliary_viewport: None,
        auxiliary_root: 0,
        worker_javascript: &[],
    }
}

fn empty_frame<'a>() -> GuestFrame<'a> {
    GuestFrame {
        buttons: 0,
        analog: 0,
        right_analog: 0,
        touches: &[],
        hits: &[],
        touch_surfaces: &[],
        touch_positions: &[],
        axis_deltas: &[],
        motion: None,
        text: &[],
        pointer: None,
        scroll: [0.0, 0.0],
    }
}

fn init_guest(cfg: OxideGuestConfig) -> OxideGuest {
    let ops = OpContext::from_ui(Ui::new());
    let mut guest = OxideGuest::new(cfg);
    guest
        .initialize(ops, &test_env())
        .expect("guest initialize");
    guest
}

fn make_fake_oxbc(fp: [u8; 32]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(56);
    buf.extend_from_slice(b"OXBC");
    buf.extend_from_slice(&5u16.to_le_bytes()); // VERSION = 5
    buf.extend_from_slice(&48u16.to_le_bytes()); // HEADER_SIZE = 48
    buf.extend_from_slice(&4u32.to_le_bytes()); // body_len = 4
    buf.extend_from_slice(&fp);
    buf.extend_from_slice(&0u32.to_le_bytes()); // checksum
    buf.extend_from_slice(&[0u8; 4]); // body
    buf
}

fn def(cx: &mut oxide_core::NativeCx<'_>, obj: oxide_core::ObjectId, name: &str, v: Value) {
    let desc = PropertyDescriptor {
        value: Some(v),
        writable: Some(true),
        enumerable: Some(true),
        configurable: Some(true),
        ..PropertyDescriptor::default()
    };
    cx.define_own_str(obj, name, &desc).unwrap();
}

#[derive(Default)]
struct AppLog {
    inits: u32,
    pres: Vec<(i32, u32, usize, Vec<i32>)>,
    steps: u32,
    views: Vec<i32>,
    checkpoints: u32,
    posts: u32,
    recovers: Vec<String>,
    next_pre_flags: u32,
    next_wake: i32,
    throw_on_step: bool,
    step_delta: i32,
}

fn register_host_pui_app(guest: &mut OxideGuest, log: Rc<RefCell<AppLog>>) {
    let mut inner = guest.inner.borrow_mut();
    let rt = inner.runtime.as_mut().unwrap();
    rt.scope(|s| {
        let app = s.new_object().unwrap();
        def(s.cx(), *app, "version", Value::int32(1));
        let schema_s = s.new_string("test:v1").unwrap();
        def(s.cx(), *app, "schema", *schema_s);

        let l_init = Rc::clone(&log);
        let init_fn: Rc<HostFn> = Rc::new(move |cx, _| {
            l_init.borrow_mut().inits += 1;
            cx.scope(|rs| {
                let m = rs.new_object().unwrap();
                def(rs.cx(), *m, "count", Value::int32(10));
                Ok(m.into())
            })
        });
        let f_init = s
            .cx()
            .new_host_function("init", 0, false, &[], init_fn)
            .unwrap();
        def(s.cx(), *app, "init", Value::object(f_init));

        let l_pre = Rc::clone(&log);
        let pre_fn: Rc<HostFn> = Rc::new(move |cx, call| {
            let tick = call.arg(cx, 0).as_int32().unwrap_or(0);
            let buttons = call.arg(cx, 1).as_int32().unwrap_or(0) as u32;
            let touches_v = call.arg(cx, 2);
            let hits_v = call.arg(cx, 3);
            let mut touch_len = 0usize;
            let mut hit_vec = Vec::new();
            if let Some(t_obj) = touches_v.as_object() {
                let len_k = cx.key_latin1(b"length").unwrap();
                let lv = cx.get(t_obj, len_k, touches_v).unwrap();
                touch_len = lv.as_int32().unwrap_or(0) as usize;
            }
            if let Some(h_obj) = hits_v.as_object() {
                let len_k = cx.key_latin1(b"length").unwrap();
                let lv = cx.get(h_obj, len_k, hits_v).unwrap();
                let hl = lv.as_int32().unwrap_or(0) as u32;
                for i in 0..hl {
                    let k = oxide_core::PropertyKey::index(i).unwrap();
                    let hv = cx.get(h_obj, k, hits_v).unwrap();
                    hit_vec.push(hv.as_int32().unwrap_or(0));
                }
            }
            let mut st = l_pre.borrow_mut();
            st.pres.push((tick, buttons, touch_len, hit_vec));
            Ok(Value::int32(st.next_pre_flags as i32))
        });
        let f_pre = s
            .cx()
            .new_host_function("pre", 4, false, &[], pre_fn)
            .unwrap();
        def(s.cx(), *app, "pre", Value::object(f_pre));

        let l_step = Rc::clone(&log);
        let step_fn: Rc<HostFn> = Rc::new(move |cx, call| {
            let root = call.arg(cx, 0);
            let (should_throw, delta) = {
                let mut st = l_step.borrow_mut();
                st.steps += 1;
                (st.throw_on_step, st.step_delta)
            };
            if let Some(obj) = root.as_object() {
                let k = cx.key_latin1(b"count").unwrap();
                let cur = cx.get(obj, k, root).unwrap().as_int32().unwrap_or(0);
                cx.set(obj, k, Value::int32(cur + delta), root).unwrap();
            }
            if should_throw {
                let err = cx.new_error(ErrorKind::Type, "boom in step").unwrap();
                return Err(Throw(err));
            }
            Ok(root)
        });
        let f_step = s
            .cx()
            .new_host_function("step", 1, false, &[], step_fn)
            .unwrap();
        def(s.cx(), *app, "step", Value::object(f_step));

        let l_view = Rc::clone(&log);
        let view_fn: Rc<HostFn> = Rc::new(move |cx, call| {
            let root = call.arg(cx, 0);
            let count = if let Some(obj) = root.as_object() {
                let k = cx.key_latin1(b"count").unwrap();
                cx.get(obj, k, root).unwrap().as_int32().unwrap_or(-1)
            } else {
                -1
            };
            l_view.borrow_mut().views.push(count);
            Ok(Value::UNDEFINED)
        });
        let f_view = s
            .cx()
            .new_host_function("view", 1, false, &[], view_fn)
            .unwrap();
        def(s.cx(), *app, "view", Value::object(f_view));

        let l_cp = Rc::clone(&log);
        let cp_fn: Rc<HostFn> = Rc::new(move |_cx, _call| {
            l_cp.borrow_mut().checkpoints += 1;
            Ok(Value::UNDEFINED)
        });
        let f_cp = s
            .cx()
            .new_host_function("checkpoint", 1, false, &[], cp_fn)
            .unwrap();
        def(s.cx(), *app, "checkpoint", Value::object(f_cp));

        let l_post = Rc::clone(&log);
        let post_fn: Rc<HostFn> = Rc::new(move |_cx, _call| {
            let mut st = l_post.borrow_mut();
            st.posts += 1;
            Ok(Value::int32(st.next_wake))
        });
        let f_post = s
            .cx()
            .new_host_function("post", 0, false, &[], post_fn)
            .unwrap();
        def(s.cx(), *app, "post", Value::object(f_post));

        let l_rec = Rc::clone(&log);
        let rec_fn: Rc<HostFn> = Rc::new(move |cx, call| {
            let msg_s = cx.to_string(call.arg(cx, 0)).unwrap();
            let msg = cx.string_lossy(msg_s).unwrap_or_default();
            l_rec.borrow_mut().recovers.push(msg);
            cx.scope(|rs| {
                let m = rs.new_object().unwrap();
                def(rs.cx(), *m, "count", Value::int32(999));
                Ok(m.into())
            })
        });
        let f_rec = s
            .cx()
            .new_host_function("recover", 1, false, &[], rec_fn)
            .unwrap();
        def(s.cx(), *app, "recover", Value::object(f_rec));

        // Call globalThis.ui.__pui_mount(app)
        let global = s.global_object();
        let ui_val = s.get_str(global, "ui").unwrap();
        let ui_obj = ui_val.get().as_object().unwrap();
        let mount_fn = s.get_str(ui_obj, "__pui_mount").unwrap();
        s.call(mount_fn.get(), ui_val.get(), &[app.into()]).unwrap();
    });

    let manual_gc = inner.config.manual_gc;
    let pui_slot = Rc::clone(&inner.pui_slot);
    let rt = inner.runtime.as_mut().unwrap();
    let app = pui::try_mount_pui_app(rt, &pui_slot, manual_gc)
        .expect("mount")
        .expect("mounted app");
    inner.pui_app = Some(app);
}

#[test]
fn rejects_mismatched_qjbc_and_oxbc_engine_fingerprints() {
    let mut guest = init_guest(OxideGuestConfig::default());

    // 1. Wrong QJBC envelope engine_abi
    let bad_abi = [0xAA; 32];
    let ok_oxbc = make_fake_oxbc(engine_fingerprint());
    let bad_env = qjbc::encode(&bad_abi, &ok_oxbc);
    assert_eq!(
        guest.evaluate_bytecode(&bad_env),
        Err(RuntimeError::UnsupportedOperation)
    );
    let err = guest.inner.borrow().last_error().unwrap().to_owned();
    assert!(
        err.contains("QJBC engine ABI fingerprint mismatch"),
        "unexpected error: {err}"
    );

    // 2. Valid QJBC engine_abi (OXBC v4 canonical), but mismatched OXBC header fingerprint
    let bad_fp_oxbc = make_fake_oxbc([0x55; 32]);
    let env_v4 = qjbc::encode(&OXIDE_ENGINE_ABI_V4_SHA256, &bad_fp_oxbc);
    assert_eq!(
        guest.evaluate_bytecode(&env_v4),
        Err(RuntimeError::UnsupportedOperation)
    );
    let err2 = guest.inner.borrow().last_error().unwrap().to_owned();
    assert!(
        err2.contains("OXBC engine fingerprint mismatch"),
        "unexpected error: {err2}"
    );

    // 3. Matching QJBC semantic fingerprint + matching OXBC header fingerprint passes pre-check
    //    (and proceeds to decoder, which rejects our 4-byte dummy body rather than fingerprint)
    let env_fp = qjbc::encode(&engine_fingerprint(), &ok_oxbc);
    assert_eq!(guest.evaluate_bytecode(&env_fp), Err(RuntimeError::Guest));
    let err3 = guest.inner.borrow().last_error().unwrap().to_owned();
    assert!(
        err3.contains("OXBC decode error"),
        "expected decode error after passing fingerprint check, got: {err3}"
    );
}

#[test]
fn protocol_v1_mount_idle_skip_pre_bitmask_and_multitouch() {
    let mut guest = init_guest(OxideGuestConfig::default());
    let log = Rc::new(RefCell::new(AppLog {
        next_pre_flags: PRE_FLAG_STEP | PRE_FLAG_VIEW | PRE_FLAG_CHECKPOINT,
        next_wake: 5,
        step_delta: 7,
        ..AppLog::default()
    }));
    register_host_pui_app(&mut guest, Rc::clone(&log));

    {
        let st = log.borrow();
        assert_eq!(st.inits, 1);
        assert_eq!(st.views, vec![10]);
        assert_eq!(st.checkpoints, 1);
        assert_eq!(st.posts, 1);
        assert!(st.pres.is_empty());
    }

    // Ticks 1..=4 are strictly before next_wake=5 with no input -> 100% idle skipped!
    for _ in 0..4 {
        guest.frame(&empty_frame()).unwrap();
    }
    {
        let st = log.borrow();
        assert!(st.pres.is_empty(), "idle frames must never enter JS");
        let counters = guest.inner.borrow().pui_counters();
        assert_eq!(counters.idle_frames_skipped, 4);
        assert_eq!(counters.active_frames, 0);
    }

    // Tick 5: wake_due -> enters JS, runs step (+7 -> 17), view, checkpoint, post
    log.borrow_mut().next_wake = -1;
    guest.frame(&empty_frame()).unwrap();
    {
        let st = log.borrow();
        assert_eq!(st.pres.len(), 1);
        assert_eq!(st.pres[0].0, 5);
        assert_eq!(st.steps, 1);
        assert_eq!(st.views, vec![10, 17]);
        assert_eq!(st.checkpoints, 2);
    }

    // Tick 6: PRE_FLAG_VIEW only (no step) driven by 3 simultaneous touch contacts!
    log.borrow_mut().next_pre_flags = PRE_FLAG_VIEW;
    let mut f = empty_frame();
    let touches = [100u32, 200u32, 300u32];
    let hits = [11i32, 22i32, 33i32];
    f.buttons = 0x0100;
    f.touches = &touches;
    f.hits = &hits;
    guest.frame(&f).unwrap();
    {
        let st = log.borrow();
        assert_eq!(st.pres.len(), 2);
        assert_eq!(st.pres[1], (6, 0x0100, 3, vec![11, 22, 33]));
        assert_eq!(st.steps, 1, "step must not run when PRE_FLAG_STEP is clear");
        assert_eq!(st.views, vec![10, 17, 17]);
    }
}

#[test]
fn protocol_v1_throwing_step_recovers_in_production_and_atomic_dev_modes() {
    // 1. Production mode (`dev_atomic_mode: false`): restores via `app.recover(err)`
    let mut guest = init_guest(OxideGuestConfig {
        dev_atomic_mode: false,
        ..OxideGuestConfig::default()
    });
    let log = Rc::new(RefCell::new(AppLog {
        next_pre_flags: PRE_FLAG_STEP | PRE_FLAG_VIEW,
        next_wake: 1,
        throw_on_step: true,
        step_delta: 5,
        ..AppLog::default()
    }));
    register_host_pui_app(&mut guest, Rc::clone(&log));

    guest.frame(&empty_frame()).expect("recovery keeps running");
    {
        let st = log.borrow();
        assert_eq!(st.recovers.len(), 1);
        assert!(st.recovers[0].contains("boom in step"));
        assert_eq!(st.views, vec![10, 999]);
        assert_eq!(guest.inner.borrow().pui_counters().step_recoveries, 1);
    }

    // Subsequent normal tick steps from recovered model (999 + 5 = 1004)
    log.borrow_mut().throw_on_step = false;
    log.borrow_mut().next_wake = 2;
    guest.frame(&empty_frame()).unwrap();
    assert_eq!(log.borrow().views, vec![10, 999, 1004]);

    // 2. Atomic dev mode (`dev_atomic_mode: true`, E2): restores untouched pre-step model (10)
    let mut dev_guest = init_guest(OxideGuestConfig {
        dev_atomic_mode: true,
        ..OxideGuestConfig::default()
    });
    let dev_log = Rc::new(RefCell::new(AppLog {
        next_pre_flags: PRE_FLAG_STEP | PRE_FLAG_VIEW,
        next_wake: 1,
        throw_on_step: true,
        step_delta: 50,
        ..AppLog::default()
    }));
    register_host_pui_app(&mut dev_guest, Rc::clone(&dev_log));

    dev_guest
        .frame(&empty_frame())
        .expect("atomic step recovery");
    {
        let st = dev_log.borrow();
        assert_eq!(st.recovers.len(), 1);
        // Untouched original model (count=10), NOT mutated 60 and NOT recover fallback 999!
        assert_eq!(st.views, vec![10, 10]);
        assert_eq!(dev_guest.inner.borrow().pui_counters().step_recoveries, 1);
    }
}

#[test]
fn command_buffer_layout_bounds_and_manual_page_change_gc() {
    let mut guest = init_guest(OxideGuestConfig {
        profile: BindingProfile::Canonical,
        manual_gc: true,
        ..OxideGuestConfig::default()
    });
    let log = Rc::new(RefCell::new(AppLog {
        next_pre_flags: 0,
        next_wake: -1,
        ..AppLog::default()
    }));
    register_host_pui_app(&mut guest, Rc::clone(&log));

    // Exercise non-retaining `flushCommands` + `getNodeBounds` + `__pui_notifyPageChange`
    {
        let mut inner = guest.inner.borrow_mut();
        let rt = inner.runtime.as_mut().unwrap();
        rt.scope(|s| {
            let global = s.global_object();
            let ui_val = s.get_str(global, "ui").unwrap();
            let ui_obj = ui_val.get().as_object().unwrap();

            // Verify ui.__buttons exposes StopWatch A/B masks
            let btns = s.get_str(ui_obj, "__buttons").unwrap();
            let btns_obj = btns.get().as_object().unwrap();
            assert_eq!(
                s.get_str(btns_obj, "A").unwrap().get().as_int32(),
                Some(0x0100)
            );
            assert_eq!(
                s.get_str(btns_obj, "B").unwrap().get().as_int32(),
                Some(0x0200)
            );

            // Build Int32Array command buffer: create Text node (id 2), set width=80, height=24,
            // set text "42", insert under root (id 1).
            let mut words: Vec<i32> = vec![
                CMD_CREATE_NODE,
                1,
                CMD_SET_PROP_INT,
                2,
                1, // WIDTH
                80,
                CMD_SET_PROP_INT,
                2,
                2, // HEIGHT
                24,
                CMD_INSERT_BEFORE,
                1,
                2,
                0,
                CMD_SET_TEXT_UTF8,
                2,
                2,
                i32::from_le_bytes([b'4', b'2', 0, 0]),
            ];
            let byte_len = words.len() * 4;
            let ab = s.new_array_buffer(byte_len).unwrap();
            let mut raw = Vec::with_capacity(byte_len);
            for w in words.drain(..) {
                raw.extend_from_slice(&w.to_le_bytes());
            }
            s.cx().array_buffer_write(*ab, 0, &raw).unwrap();
            let i32_ctor = s.get_str(global, "Int32Array").unwrap();
            let i32_arr = s.cx().construct(i32_ctor.get(), &[ab.into()], i32_ctor.get()).unwrap();
            let i32_rooted = s.root(i32_arr);

            let flush_fn = s.get_str(ui_obj, "flushCommands").unwrap();
            let count = s
                .call(
                    flush_fn.get(),
                    ui_val.get(),
                    &[i32_rooted.get(), Value::int32((raw.len() / 4) as i32)],
                )
                .unwrap();
            assert_eq!(count.get().as_int32(), Some(5));

            // Query layout bounds of node 2 via `ui.getNodeBounds(2)` (backed by PocketJS op 63)
            let bounds_fn = s.get_str(ui_obj, "getNodeBounds").unwrap();
            let rect_val = s
                .call(bounds_fn.get(), ui_val.get(), &[Value::int32(2)])
                .unwrap();
            let rect_obj = rect_val.get().as_object().expect("bounds object");
            assert_eq!(s.get_str(rect_obj, "w").unwrap().get().as_int32(), Some(80));
            assert_eq!(s.get_str(rect_obj, "h").unwrap().get().as_int32(), Some(24));

            // Request page-change manual GC
            let notify_fn = s.get_str(ui_obj, "__pui_notifyPageChange").unwrap();
            s.call(notify_fn.get(), ui_val.get(), &[]).unwrap();
        });
    }

    // Idle frame executes the pending manual page-change GC exactly once
    guest.frame(&empty_frame()).unwrap();
    assert_eq!(guest.inner.borrow().pui_counters().manual_gc_runs, 1);

    // Subsequent idle frame with zero allocations executes zero additional GCs
    guest.frame(&empty_frame()).unwrap();
    assert_eq!(guest.inner.borrow().pui_counters().manual_gc_runs, 1);
}

struct MockM5Bridge {
    sent: Rc<RefCell<Vec<String>>>,
    pending_values: Vec<(&'static str, f64)>,
}

impl M5DeviceBridge for MockM5Bridge {
    fn poll_values(&mut self, sink: &mut dyn FnMut(BridgeValue<'_>)) {
        for (name, value) in self.pending_values.drain(..) {
            sink(BridgeValue::Number { name, value });
        }
    }

    fn dispatch_request(&mut self, req: &str) -> bool {
        self.sent.borrow_mut().push(String::from(req));
        true
    }
}

#[test]
fn typed_stopwatch_ports_bridge_hardware_and_respect_idle_skip() {
    let sent = Rc::new(RefCell::new(Vec::new()));
    let ops = OpContext::from_ui(Ui::new());
    let mut guest = OxideGuest::new(OxideGuestConfig::default());
    guest.set_m5_bridge(Box::new(MockM5Bridge {
        sent: Rc::clone(&sent),
        pending_values: vec![
            ("hour", 9.0),
            ("minute", 41.0),
            ("second", 15.0),
            ("batteryLevel", 85.0),
            ("charging", 1.0),
            ("accelZ", 0.98),
        ],
    }));
    guest.initialize(ops, &test_env()).unwrap();

    // Call typed port commands & requests directly via `ui.__pui_ports`
    let rtc_hour = Rc::new(RefCell::new(0i32));
    {
        let mut inner = guest.inner.borrow_mut();
        let rt = inner.runtime.as_mut().unwrap();
        let h_cell = Rc::clone(&rtc_hour);
        rt.scope(|s| {
            let global = s.global_object();
            let ui_val = s.get_str(global, "ui").unwrap();
            let ui_obj = ui_val.get().as_object().unwrap();
            let ports_val = s.get_str(ui_obj, "__pui_ports").unwrap();
            let ports_obj = ports_val.get().as_object().unwrap();

            // m5.buzzer.beep(440, 100) -> "tone 69.00 0.100"
            let buzzer = s.get_str(ports_obj, "m5.buzzer").unwrap();
            let beep = s.get_str(buzzer.get().as_object().unwrap(), "beep").unwrap();
            s.call(
                beep.get(),
                buzzer.get(),
                &[Value::int32(440), Value::int32(100)],
            )
            .unwrap();

            // m5.vibe.pulse(60, 40) -> "vibrate 40 60"
            let vibe = s.get_str(ports_obj, "m5.vibe").unwrap();
            let pulse = s.get_str(vibe.get().as_object().unwrap(), "pulse").unwrap();
            s.call(
                pulse.get(),
                vibe.get(),
                &[Value::int32(60), Value::int32(40)],
            )
            .unwrap();

            // m5.power.setBrightness(75) -> "brightness 75 1"
            let power = s.get_str(ports_obj, "m5.power").unwrap();
            let set_br = s
                .get_str(power.get().as_object().unwrap(), "setBrightness")
                .unwrap();
            s.call(set_br.get(), power.get(), &[Value::int32(75)])
                .unwrap();

            // m5.rtc.read(1, reply) -> reads polled RTC hour=9
            let rtc = s.get_str(ports_obj, "m5.rtc").unwrap();
            let read_fn = s.get_str(rtc.get().as_object().unwrap(), "read").unwrap();
            let reply_cb: Rc<HostFn> = Rc::new(move |cx, call| {
                let snap = call.arg(cx, 1);
                if let Some(obj) = snap.as_object() {
                    let k = cx.key_latin1(b"hour").unwrap();
                    let v = cx.get(obj, k, snap).unwrap().as_int32().unwrap_or(0);
                    *h_cell.borrow_mut() = v;
                }
                Ok(Value::UNDEFINED)
            });
            let f_reply = s
                .cx()
                .new_host_function("reply", 2, false, &[], reply_cb)
                .unwrap();
            s.call(
                read_fn.get(),
                rtc.get(),
                &[Value::int32(1), Value::object(f_reply)],
            )
            .unwrap();
        });
    }

    assert_eq!(*rtc_hour.borrow(), 9);
    let dispatched = sent.borrow();
    assert_eq!(dispatched[0], "tone 69.00 0.100");
    assert_eq!(dispatched[1], "vibrate 40 60");
    assert_eq!(dispatched[2], "brightness 75 1");
}

#[test]
fn optional_e2e_compiled_perceus_ui_stopwatch_in_pocketjs() {
    let Ok(oxc_path) = std::env::var("POCKET_OXIDE_E2E_OXC") else {
        return;
    };
    let oxc = std::fs::read(&oxc_path).expect("read compiled app.oxc");
    let mut ui = Ui::new();
    if let Ok(styles_path) = std::env::var("POCKET_OXIDE_E2E_STYLES") {
        let styles = std::fs::read(&styles_path).expect("read styles.bin");
        assert!(
            ui.load_styles(&styles),
            "pocketjs_core::Ui rejected DCST styles.bin"
        );
    }

    let sent = Rc::new(RefCell::new(Vec::new()));
    let ops = OpContext::from_ui(ui);
    let mut guest = OxideGuest::new(OxideGuestConfig {
        profile: BindingProfile::Idf,
        manual_gc: true,
        ..OxideGuestConfig::default()
    });
    guest.set_m5_bridge(Box::new(MockM5Bridge {
        sent: Rc::clone(&sent),
        pending_values: vec![
            ("hour", 10.0),
            ("minute", 25.0),
            ("second", 30.0),
            ("batteryLevel", 92.0),
            ("charging", 0.0),
            ("brightness", 80.0),
            ("volume", 70.0),
        ],
    }));
    guest.initialize(ops, &test_env()).expect("initialize");

    let env_bytes = qjbc::encode(&OXIDE_ENGINE_ABI_V4_SHA256, &oxc);
    if let Err(e) = guest.evaluate_bytecode(&env_bytes) {
        let msg = guest.inner.borrow().last_error().unwrap_or("unknown").to_owned();
        panic!("evaluate_bytecode failed ({e:?}): {msg}");
    }
    assert!(
        guest.inner.borrow().is_pui_mounted(),
        "compiled app.oxc must mount via Protocol v1"
    );

    // Run 120 frames: idle frames + Button A/B presses + 1Hz WatchFace ticks
    let gc_before = guest
        .inner
        .borrow()
        .memory_report()
        .unwrap()
        .gc
        .collections;
    let ps_after_boot = guest.inner.borrow().perceus_stats();
    for tick in 1..=120u32 {
        let mut f = empty_frame();
        if tick == 10 {
            f.buttons = 0x0100; // Button A press -> Launcher
        } else if tick == 20 {
            f.buttons = 0x0200; // Button B press -> next app
        } else if tick == 30 {
            f.buttons = 0x0100; // Button A press -> open Stopwatch
        } else if tick == 40 {
            f.buttons = 0x0100; // Button A press -> Start Stopwatch (60 Hz tick)
        }
        if let Err(e) = guest.frame(&f) {
            let msg = guest.inner.borrow().last_error().unwrap_or("unknown").to_owned();
            panic!("frame {tick} failed ({e:?}): {msg}");
        }
    }
    let inner = guest.inner.borrow();
    let counters = inner.pui_counters();
    let rep = inner.memory_report().unwrap();
    let ps = inner.perceus_stats();
    std::eprintln!(
        "E2E stopwatch-perceus: counters={counters:?} gc={} (before={gc_before}) ps_boot={ps_after_boot:?} ps_end={ps:?}",
        rep.gc.collections
    );
    assert_eq!(counters.step_recoveries, 0, "no step errors expected");
    assert_eq!(counters.view_errors, 0, "no view errors expected");
    assert!(
        counters.idle_frames_skipped > 0,
        "expected idle frames to skip JS: {counters:?}"
    );
    assert_eq!(
        rep.gc.collections - gc_before,
        counters.manual_gc_runs,
        "only manual GC runs should occur (0 forced growth GCs); gc={} before={} manual={}",
        rep.gc.collections,
        gc_before,
        counters.manual_gc_runs
    );
    assert!(
        ps.packed_allocs > 0 && ps.packed_inflations == 0,
        "expected PackedStruct model with zero inflations: {ps:?}"
    );
    assert!(
        ps.drop_reg_calls > ps_after_boot.drop_reg_calls
            || ps.reuse_packed_hits > ps_after_boot.reuse_packed_hits
            || ps.eager_drops_packed > ps_after_boot.eager_drops_packed,
        "expected active Perceus ops during frames: boot={ps_after_boot:?} end={ps:?}"
    );
}
