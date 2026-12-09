//! Typed Perceus-UI v1 device ports (`ui.__pui_ports`) bridged to M5Stack
//! hardware services (`docs/perceus-ui/implementation.md` §8.6).
//!
//! Hardware polling runs in Rust before the idle-frame check so idle frames
//! incur zero JavaScript entries and zero heap allocations.

use alloc::{
    boxed::Box,
    collections::BTreeMap,
    format,
    rc::Rc,
    string::{String, ToString},
};
use core::cell::RefCell;

use oxide_core::vm::native::HostFn;
use oxide_core::{
    ErrorKind, Handle, HeapError, NativeCx, ObjectId, PropertyDescriptor, Runtime, Throw, Value,
};

/// One value sample polled from the firmware device bridge.
#[derive(Clone, Copy, Debug)]
pub enum BridgeValue<'a> {
    Number { name: &'a str, value: f64 },
    Text { name: &'a str, text: &'a str },
    Array { name: &'a str, values: &'a [f64] },
}

/// Platform-neutral hardware bridge trait implemented by the ESP-IDF C ABI
/// adapter (`programs/esp-idf/archive/src/oxide.rs`) and test harnesses.
pub trait M5DeviceBridge {
    fn poll_values(&mut self, sink: &mut dyn FnMut(BridgeValue<'_>));
    fn dispatch_request(&mut self, req: &str) -> bool;
}

/// Cached hardware state mirrored from the board bridge plus active stream
/// subscriptions and in-memory `data.fs` settings cache.
pub struct M5PortState {
    pub bridge: Option<Box<dyn M5DeviceBridge>>,
    pub year: i32,
    pub month: i32,
    pub day: i32,
    pub weekday: i32,
    pub hour: i32,
    pub minute: i32,
    pub second: i32,
    pub battery_pct: i32,
    pub charging: bool,
    pub voltage_mv: i32,
    pub ax: f64,
    pub ay: f64,
    pub az: f64,
    pub gx: f64,
    pub gy: f64,
    pub gz: f64,
    pub brightness: i32,
    pub volume: i32,
    pub button_sfx: bool,
    pub button_vibrate: bool,
    pub imu_stream_cb: Option<Handle>,
    pub power_stream_cb: Option<Handle>,
    pub imu_dirty: bool,
    pub power_dirty: bool,
    pub fs_store: BTreeMap<String, String>,
}

impl Default for M5PortState {
    fn default() -> Self {
        Self {
            bridge: None,
            year: 2026,
            month: 12,
            day: 9,
            weekday: 3,
            hour: 12,
            minute: 0,
            second: 0,
            battery_pct: 100,
            charging: false,
            voltage_mv: 4100,
            ax: 0.0,
            ay: 0.0,
            az: 1.0,
            gx: 0.0,
            gy: 0.0,
            gz: 0.0,
            brightness: 80,
            volume: 80,
            button_sfx: true,
            button_vibrate: true,
            imu_stream_cb: None,
            power_stream_cb: None,
            imu_dirty: false,
            power_dirty: false,
            fs_store: BTreeMap::new(),
        }
    }
}

impl M5PortState {
    /// Polls pending hardware values in Rust with zero JS allocations.
    /// Returns `true` only when an actively subscribed stream has fresh data
    /// that requires waking JavaScript on this frame.
    pub fn poll_bridge(&mut self) -> bool {
        if self.imu_stream_cb.is_none() && self.power_stream_cb.is_none() {
            return false;
        }
        let Some(mut bridge) = self.bridge.take() else {
            return self.has_pending_stream_delivery();
        };
        let mut imu_updated = false;
        let mut power_changed = false;
        bridge.poll_values(&mut |val| {
            let BridgeValue::Number { name, value } = val else {
                return;
            };
            match name {
                "year" => self.year = value as i32,
                "month" => self.month = value as i32,
                "day" => self.day = value as i32,
                "weekday" => self.weekday = value as i32,
                "hour" => self.hour = value as i32,
                "minute" => self.minute = value as i32,
                "second" => self.second = value as i32,
                "batteryLevel" => {
                    let pct = (value as i32).clamp(0, 100);
                    if pct != self.battery_pct {
                        self.battery_pct = pct;
                        self.voltage_mv = 3500 + pct * 7;
                        power_changed = true;
                    }
                }
                "charging" => {
                    let ch = value != 0.0;
                    if ch != self.charging {
                        self.charging = ch;
                        power_changed = true;
                    }
                }
                "accelX" => {
                    self.ax = value;
                    imu_updated = true;
                }
                "accelY" => {
                    self.ay = value;
                    imu_updated = true;
                }
                "accelZ" => {
                    self.az = value;
                    imu_updated = true;
                }
                "gyroX" => {
                    self.gx = value;
                    imu_updated = true;
                }
                "gyroY" => {
                    self.gy = value;
                    imu_updated = true;
                }
                "gyroZ" => {
                    self.gz = value;
                    imu_updated = true;
                }
                "brightness" => self.brightness = (value as i32).clamp(0, 100),
                "volume" => self.volume = (value as i32).clamp(0, 100),
                "buttonSfx" => self.button_sfx = value != 0.0,
                "buttonVibrate" => self.button_vibrate = value != 0.0,
                _ => {}
            }
        });
        self.bridge = Some(bridge);
        if imu_updated && self.imu_stream_cb.is_some() {
            self.imu_dirty = true;
        }
        if power_changed && self.power_stream_cb.is_some() {
            self.power_dirty = true;
        }
        self.has_pending_stream_delivery()
    }

    pub fn has_pending_stream_delivery(&self) -> bool {
        (self.imu_dirty && self.imu_stream_cb.is_some())
            || (self.power_dirty && self.power_stream_cb.is_some())
    }

    pub fn dispatch(&mut self, req: &str) -> bool {
        if let Some(b) = &mut self.bridge {
            b.dispatch_request(req)
        } else {
            false
        }
    }

    pub fn release_handles(&mut self, rt: &mut Runtime) {
        if let Some(h) = self.imu_stream_cb.take() {
            rt.release(h);
        }
        if let Some(h) = self.power_stream_cb.take() {
            rt.release(h);
        }
        self.imu_dirty = false;
        self.power_dirty = false;
    }
}

/// Deliver any pending `m5.imu.samples` / `m5.power.status` stream payloads to
/// their active JS callbacks before `app.pre` drains stream events.
pub fn deliver_active_streams(
    cx: &mut NativeCx<'_>,
    state: &Rc<RefCell<M5PortState>>,
) -> Result<(), Throw> {
    let (imu_job, power_job) = {
        let mut st = state.borrow_mut();
        let imu = if st.imu_dirty {
            st.imu_dirty = false;
            st.imu_stream_cb
                .map(|h| (h, st.ax, st.ay, st.az, st.gx, st.gy, st.gz))
        } else {
            None
        };
        let power = if st.power_dirty {
            st.power_dirty = false;
            st.power_stream_cb
                .map(|h| (h, st.battery_pct, st.charging, st.voltage_mv))
        } else {
            None
        };
        (imu, power)
    };

    if let Some((cb_h, ax, ay, az, gx, gy, gz)) = imu_job {
        cx.scope(|s| -> Result<(), Throw> {
            let obj = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *obj, "ax", Value::number(ax))?;
            define_data(s.cx(), *obj, "ay", Value::number(ay))?;
            define_data(s.cx(), *obj, "az", Value::number(az))?;
            define_data(s.cx(), *obj, "gx", Value::number(gx))?;
            define_data(s.cx(), *obj, "gy", Value::number(gy))?;
            define_data(s.cx(), *obj, "gz", Value::number(gz))?;
            let cb = s.cx().held(cb_h);
            let _ = s.cx().call(cb, Value::UNDEFINED, &[obj.into()])?;
            Ok(())
        })?;
    }

    if let Some((cb_h, pct, charging, voltage_mv)) = power_job {
        cx.scope(|s| -> Result<(), Throw> {
            let obj = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *obj, "batteryPct", Value::int32(pct))?;
            define_data(s.cx(), *obj, "charging", Value::bool(charging))?;
            define_data(s.cx(), *obj, "voltageMv", Value::int32(voltage_mv))?;
            let cb = s.cx().held(cb_h);
            let _ = s.cx().call(cb, Value::UNDEFINED, &[obj.into()])?;
            Ok(())
        })?;
    }

    Ok(())
}

/// Convert Hz to MIDI note number in `#![no_std]` (`69 + 12 * log2(hz / 440)`).
pub fn hz_to_midi(hz: f64) -> f64 {
    if !hz.is_finite() || hz <= 0.0 {
        return 69.0;
    }
    let r = hz / 440.0;
    let bits = r.to_bits();
    let exp = (((bits >> 52) & 0x7ff) as i32) - 1023;
    let mant_bits = (bits & 0x000f_ffff_ffff_ffff) | (1023u64 << 52);
    let m = f64::from_bits(mant_bits); // in [1.0, 2.0)
    let u = (m - 1.0) / (m + 1.0);
    let u2 = u * u;
    let ln_m = 2.0 * u * (1.0 + u2 * (1.0 / 3.0 + u2 * (1.0 / 5.0 + u2 / 7.0)));
    let log2_m = ln_m * core::f64::consts::LOG2_E;
    69.0 + 12.0 * (exp as f64 + log2_m)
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

fn heap_throw(cx: &mut NativeCx<'_>, _err: HeapError) -> Throw {
    Throw(Value::object(
        cx.intrinsic(oxide_core::Intrinsic::OutOfMemoryError),
    ))
}

fn arg_f64(cx: &mut NativeCx<'_>, val: Value, default: f64) -> Result<f64, Throw> {
    if val.is_undefined() || val.is_null() {
        Ok(default)
    } else if let Some(i) = val.as_int32() {
        Ok(i as f64)
    } else {
        cx.to_number(val)
    }
}

fn extract_json_int(content: &str, key: &str) -> Option<i32> {
    let needle = format!("\"{key}\"");
    let idx = content.find(&needle)?;
    let rest = &content[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    let end = after
        .find(|c: char| !c.is_ascii_digit() && c != '-')
        .unwrap_or(after.len());
    after[..end].parse::<i32>().ok()
}

fn extract_json_bool(content: &str, key: &str) -> Option<bool> {
    let needle = format!("\"{key}\"");
    let idx = content.find(&needle)?;
    let rest = &content[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if after.starts_with("true") {
        Some(true)
    } else if after.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

/// Install `ui.__pui_ports` with the 6 typed M5Stack StopWatch ports:
/// `m5.buzzer`, `m5.vibe`, `m5.imu`, `m5.rtc`, `m5.power`, and `data.fs`.
pub fn mount_pui_ports(
    cx: &mut NativeCx<'_>,
    ui_obj: ObjectId,
    state: Rc<RefCell<M5PortState>>,
) -> Result<(), Throw> {
    cx.scope(|s| {
        let ports = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;

        // 1. m5.buzzer: beep(hz, ms), alarmTone(patternId)
        {
            let buzzer = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;
            let st_beep = Rc::clone(&state);
            let beep_fn: Rc<HostFn> = Rc::new(move |cx, call| {
                let hz = arg_f64(cx, call.arg(cx, 0), 880.0)?;
                let ms = arg_f64(cx, call.arg(cx, 1), 60.0)?;
                let midi = hz_to_midi(hz);
                let sec = (ms / 1000.0).clamp(0.01, 10.0);
                let cmd = format!("tone {midi:.2} {sec:.3}");
                st_beep.borrow_mut().dispatch(&cmd);
                Ok(Value::UNDEFINED)
            });
            let f_beep = s
                .cx()
                .new_host_function_non_retaining("beep", 2, &[], beep_fn)
                .map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *buzzer, "beep", Value::object(f_beep))?;

            let st_alarm = Rc::clone(&state);
            let alarm_fn: Rc<HostFn> = Rc::new(move |cx, call| {
                let pattern = arg_f64(cx, call.arg(cx, 0), 0.0)? as i32;
                let mut st = st_alarm.borrow_mut();
                let cmd = format!("alarm_ring {}", if pattern > 0 { 1 } else { 0 });
                st.dispatch(&cmd);
                if pattern > 0 {
                    st.dispatch("tone 84.00 0.120");
                }
                Ok(Value::UNDEFINED)
            });
            let f_alarm = s
                .cx()
                .new_host_function_non_retaining("alarmTone", 1, &[], alarm_fn)
                .map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *buzzer, "alarmTone", Value::object(f_alarm))?;
            define_data(s.cx(), *ports, "m5.buzzer", buzzer.into())?;
        }

        // 2. m5.vibe: pulse(dutyPct, ms)
        {
            let vibe = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;
            let st_pulse = Rc::clone(&state);
            let pulse_fn: Rc<HostFn> = Rc::new(move |cx, call| {
                let duty = (arg_f64(cx, call.arg(cx, 0), 50.0)? as i32).clamp(0, 100);
                let ms = (arg_f64(cx, call.arg(cx, 1), 30.0)? as i32).clamp(1, 5000);
                let cmd = format!("vibrate {ms} {duty}");
                st_pulse.borrow_mut().dispatch(&cmd);
                Ok(Value::UNDEFINED)
            });
            let f_pulse = s
                .cx()
                .new_host_function_non_retaining("pulse", 2, &[], pulse_fn)
                .map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *vibe, "pulse", Value::object(f_pulse))?;
            define_data(s.cx(), *ports, "m5.vibe", vibe.into())?;
        }

        // 3. m5.imu: samples stream { start(cb), stop() }
        {
            let imu = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;
            let samples = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;

            let st_start = Rc::clone(&state);
            let start_fn: Rc<HostFn> = Rc::new(move |cx, call| {
                let cb = call.arg(cx, 0);
                if !cx.is_callable(cb) {
                    return Err(Throw(
                        cx.new_error(ErrorKind::Type, "m5.imu.samples.start expects a callback")
                            .unwrap_or(Value::UNDEFINED),
                    ));
                }
                let h = cx.hold(cb);
                let mut st = st_start.borrow_mut();
                if let Some(old) = st.imu_stream_cb.replace(h) {
                    cx.release(old);
                }
                st.imu_dirty = true;
                Ok(Value::UNDEFINED)
            });
            let f_start = s
                .cx()
                .new_host_function("start", 1, false, &[], start_fn)
                .map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *samples, "start", Value::object(f_start))?;

            let st_stop = Rc::clone(&state);
            let stop_fn: Rc<HostFn> = Rc::new(move |cx, _call| {
                let mut st = st_stop.borrow_mut();
                if let Some(old) = st.imu_stream_cb.take() {
                    cx.release(old);
                }
                st.imu_dirty = false;
                Ok(Value::UNDEFINED)
            });
            let f_stop = s
                .cx()
                .new_host_function("stop", 0, false, &[], stop_fn)
                .map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *samples, "stop", Value::object(f_stop))?;
            define_data(s.cx(), *imu, "samples", samples.into())?;
            define_data(s.cx(), *ports, "m5.imu", imu.into())?;
        }

        // 4. m5.rtc: read(reqId, reply), write(hour, minute, second)
        {
            let rtc = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;
            let st_read = Rc::clone(&state);
            let read_fn: Rc<HostFn> = Rc::new(move |cx, call| {
                let reply = call.arg(cx, call.argc().saturating_sub(1));
                if !cx.is_callable(reply) {
                    return Ok(Value::UNDEFINED);
                }
                let (hour, minute, second, day, month, weekday) = {
                    let st = st_read.borrow();
                    (st.hour, st.minute, st.second, st.day, st.month, st.weekday)
                };
                cx.scope(|rs| {
                    let snap = rs.new_object().map_err(|e| heap_throw(rs.cx(), e))?;
                    define_data(rs.cx(), *snap, "hour", Value::int32(hour))?;
                    define_data(rs.cx(), *snap, "minute", Value::int32(minute))?;
                    define_data(rs.cx(), *snap, "second", Value::int32(second))?;
                    define_data(rs.cx(), *snap, "day", Value::int32(day))?;
                    define_data(rs.cx(), *snap, "month", Value::int32(month))?;
                    define_data(rs.cx(), *snap, "weekday", Value::int32(weekday))?;
                    let _ = rs
                        .cx()
                        .call(reply, Value::UNDEFINED, &[Value::TRUE, snap.into()])?;
                    Ok(Value::UNDEFINED)
                })
            });
            let f_read = s
                .cx()
                .new_host_function("read", 2, false, &[], read_fn)
                .map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *rtc, "read", Value::object(f_read))?;

            let st_write = Rc::clone(&state);
            let write_fn: Rc<HostFn> = Rc::new(move |cx, call| {
                let h = (arg_f64(cx, call.arg(cx, 0), 0.0)? as i32).clamp(0, 23);
                let m = (arg_f64(cx, call.arg(cx, 1), 0.0)? as i32).clamp(0, 59);
                let sec = (arg_f64(cx, call.arg(cx, 2), 0.0)? as i32).clamp(0, 59);
                let mut st = st_write.borrow_mut();
                st.hour = h;
                st.minute = m;
                st.second = sec;
                let cmd = format!("rtc {} {} {} {} {} {}", st.year, st.month, st.day, h, m, sec);
                st.dispatch(&cmd);
                Ok(Value::UNDEFINED)
            });
            let f_write = s
                .cx()
                .new_host_function_non_retaining("write", 3, &[], write_fn)
                .map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *rtc, "write", Value::object(f_write))?;
            define_data(s.cx(), *ports, "m5.rtc", rtc.into())?;
        }

        // 5. m5.power: status stream { start(cb), stop() }, setBrightness(pct), setVolume(pct)
        {
            let power = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;
            let status = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;

            let st_start = Rc::clone(&state);
            let start_fn: Rc<HostFn> = Rc::new(move |cx, call| {
                let cb = call.arg(cx, 0);
                if !cx.is_callable(cb) {
                    return Err(Throw(
                        cx.new_error(
                            ErrorKind::Type,
                            "m5.power.status.start expects a callback",
                        )
                        .unwrap_or(Value::UNDEFINED),
                    ));
                }
                let h = cx.hold(cb);
                let mut st = st_start.borrow_mut();
                if let Some(old) = st.power_stream_cb.replace(h) {
                    cx.release(old);
                }
                st.power_dirty = true;
                Ok(Value::UNDEFINED)
            });
            let f_start = s
                .cx()
                .new_host_function("start", 1, false, &[], start_fn)
                .map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *status, "start", Value::object(f_start))?;

            let st_stop = Rc::clone(&state);
            let stop_fn: Rc<HostFn> = Rc::new(move |cx, _call| {
                let mut st = st_stop.borrow_mut();
                if let Some(old) = st.power_stream_cb.take() {
                    cx.release(old);
                }
                st.power_dirty = false;
                Ok(Value::UNDEFINED)
            });
            let f_stop = s
                .cx()
                .new_host_function("stop", 0, false, &[], stop_fn)
                .map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *status, "stop", Value::object(f_stop))?;
            define_data(s.cx(), *power, "status", status.into())?;

            let st_br = Rc::clone(&state);
            let br_fn: Rc<HostFn> = Rc::new(move |cx, call| {
                let pct = (arg_f64(cx, call.arg(cx, 0), 80.0)? as i32).clamp(10, 100);
                let mut st = st_br.borrow_mut();
                st.brightness = pct;
                let cmd = format!("brightness {pct} 1");
                st.dispatch(&cmd);
                Ok(Value::UNDEFINED)
            });
            let f_br = s
                .cx()
                .new_host_function_non_retaining("setBrightness", 1, &[], br_fn)
                .map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *power, "setBrightness", Value::object(f_br))?;

            let st_vol = Rc::clone(&state);
            let vol_fn: Rc<HostFn> = Rc::new(move |cx, call| {
                let pct = (arg_f64(cx, call.arg(cx, 0), 80.0)? as i32).clamp(0, 100);
                let mut st = st_vol.borrow_mut();
                st.volume = pct;
                let cmd = format!("volume {pct} 1");
                st.dispatch(&cmd);
                Ok(Value::UNDEFINED)
            });
            let f_vol = s
                .cx()
                .new_host_function_non_retaining("setVolume", 1, &[], vol_fn)
                .map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *power, "setVolume", Value::object(f_vol))?;
            define_data(s.cx(), *ports, "m5.power", power.into())?;
        }

        // 6. data.fs: readText(reqId, path, reply), writeText(path, content)
        {
            let fs = s.new_object().map_err(|e| heap_throw(s.cx(), e))?;

            let st_read = Rc::clone(&state);
            let read_fn: Rc<HostFn> = Rc::new(move |cx, call| {
                let path_val = call.arg(cx, 1);
                let reply = call.arg(cx, call.argc().saturating_sub(1));
                if !cx.is_callable(reply) {
                    return Ok(Value::UNDEFINED);
                }
                let path_s = cx.to_string(path_val)?;
                let path = cx.string_lossy(path_s).unwrap_or_default();
                let payload = {
                    let st = st_read.borrow();
                    if let Some(existing) = st.fs_store.get(&path) {
                        Some(existing.clone())
                    } else if path.contains("settings") {
                        Some(format!(
                            "{{\"brightness\":{},\"volume\":{},\"haptics\":{},\"buttonSfx\":{}}}",
                            st.brightness, st.volume, st.button_vibrate, st.button_sfx
                        ))
                    } else {
                        None
                    }
                };
                cx.scope(|rs| {
                    let val = match payload {
                        Some(ref text) => {
                            let st_val = rs
                                .new_string(text)
                                .map_err(|e| heap_throw(rs.cx(), e))?;
                            *st_val
                        }
                        None => Value::NULL,
                    };
                    let _ = rs
                        .cx()
                        .call(reply, Value::UNDEFINED, &[Value::TRUE, val])?;
                    Ok(Value::UNDEFINED)
                })
            });
            let f_read = s
                .cx()
                .new_host_function("readText", 3, false, &[], read_fn)
                .map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *fs, "readText", Value::object(f_read))?;

            let st_write = Rc::clone(&state);
            let write_fn: Rc<HostFn> = Rc::new(move |cx, call| {
                let p_s = cx.to_string(call.arg(cx, 0))?;
                let c_s = cx.to_string(call.arg(cx, 1))?;
                let path = cx.string_lossy(p_s).unwrap_or_default();
                let content = cx.string_lossy(c_s).unwrap_or_default();
                let mut st = st_write.borrow_mut();
                if let Some(br) = extract_json_int(&content, "brightness") {
                    st.brightness = br.clamp(10, 100);
                    let cmd = format!("brightness {} 1", st.brightness);
                    st.dispatch(&cmd);
                }
                if let Some(vol) = extract_json_int(&content, "volume") {
                    st.volume = vol.clamp(0, 100);
                    let cmd = format!("volume {} 1", st.volume);
                    st.dispatch(&cmd);
                }
                if let Some(hap) = extract_json_bool(&content, "haptics") {
                    st.button_vibrate = hap;
                    let cmd = format!("button_vibrate {} 1", if hap { 1 } else { 0 });
                    st.dispatch(&cmd);
                }
                if let Some(sfx) = extract_json_bool(&content, "buttonSfx") {
                    st.button_sfx = sfx;
                    let cmd = format!("button_sfx {} 1", if sfx { 1 } else { 0 });
                    st.dispatch(&cmd);
                }
                st.fs_store.insert(path, content.to_string());
                Ok(Value::UNDEFINED)
            });
            let f_write = s
                .cx()
                .new_host_function("writeText", 2, false, &[], write_fn)
                .map_err(|e| heap_throw(s.cx(), e))?;
            define_data(s.cx(), *fs, "writeText", Value::object(f_write))?;
            define_data(s.cx(), *ports, "data.fs", fs.into())?;
        }

        define_data(s.cx(), ui_obj, "__pui_ports", ports.into())
    })
}
