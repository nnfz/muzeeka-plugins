mod muzeeka_plugin;

use std::os::raw::c_int;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use muzeeka_plugin::{MuzeekaHost, MUZEEKA_PLUGIN_ABI};
use serde_json::{json, Value};

struct State {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    host: MuzeekaHost,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

const DEFAULT_PORT: u64 = 8765;

fn parse_port(value: &Value) -> Option<u64> {
    let raw = match value {
        Value::Object(map) => map.get("value").or_else(|| map.get("port"))?,
        other => other,
    };
    let port = match raw {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.trim().parse::<u64>().ok(),
        _ => None,
    }?;
    if (1024..=65535).contains(&port) {
        Some(port)
    } else {
        None
    }
}

fn read_port(host: &MuzeekaHost) -> u64 {
    if let Ok(v) = host.call("settings.get", &json!({ "key": "port" }).to_string()) {
        if let Some(p) = parse_port(&v) {
            return p;
        }
    }
    if let Ok(v) = host.call("settings.get", "{}") {
        if let Some(p) = parse_port(&v) {
            return p;
        }
    }
    DEFAULT_PORT
}

fn log(host: &MuzeekaHost, level: &str, message: String) {
    let _ = host.call(level, &json!({ "message": message }).to_string());
}

fn serve(host: &MuzeekaHost, port: u64) -> bool {
    let payload = json!({
        "port": port,
        "staticDir": "ui",
        "mount": ["player-api"]
    });
    match host.call("http.serve", &payload.to_string()) {
        Ok(_) => {
            log(host, "log.info", format!("remote listening on port {port}"));
            true
        }
        Err(err) => {
            log(
                host,
                "log.error",
                format!("http.serve on {port} failed: {err}"),
            );
            false
        }
    }
}

#[no_mangle]
pub extern "C" fn muzeeka_plugin_abi() -> u32 {
    MUZEEKA_PLUGIN_ABI
}

#[no_mangle]
pub extern "C" fn muzeeka_plugin_start(host: *const MuzeekaHost) -> c_int {
    if host.is_null() {
        return 1;
    }
    let host = unsafe { *host };

    let mut current = read_port(&host);
    if !serve(&host, current) {
        return 2;
    }

    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let thread = thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            for _ in 0..10 {
                if flag.load(Ordering::Relaxed) {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
            let wanted = read_port(&host);
            if wanted != current {
                let _ = host.call("http.stop", "{}");
                if serve(&host, wanted) {
                    current = wanted;
                } else if serve(&host, current) {
                    log(&host, "log.error", format!("kept previous port {current}"));
                }
            }
        }
    });

    if let Ok(mut slot) = STATE.lock() {
        *slot = Some(State {
            stop,
            thread: Some(thread),
            host,
        });
    }
    0
}

#[no_mangle]
pub extern "C" fn muzeeka_plugin_stop() {
    let state = STATE.lock().ok().and_then(|mut slot| slot.take());
    if let Some(mut state) = state {
        state.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = state.thread.take() {
            let _ = handle.join();
        }
        let _ = state.host.call("http.stop", "{}");
    }
}
