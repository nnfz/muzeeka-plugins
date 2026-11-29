mod muzeeka_plugin;

use std::os::raw::c_int;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use muzeeka_plugin::{MuzeekaHost, MUZEEKA_PLUGIN_ABI};
use serde_json::{json, Value};

static HOST: Mutex<Option<MuzeekaHost>> = Mutex::new(None);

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

    let port = read_port(&host);
    let payload = json!({
        "port": port,
        "staticDir": "ui",
        "mount": ["player-api"]
    })
    .to_string();

    let mut last_error = String::new();
    for _ in 0..10 {
        match host.call("http.serve", &payload) {
            Ok(_) => {
                log(
                    &host,
                    "log.info",
                    format!("remote listening on port {port}"),
                );
                if let Ok(mut slot) = HOST.lock() {
                    *slot = Some(host);
                }
                return 0;
            }
            Err(err) => {
                last_error = err;
                thread::sleep(Duration::from_millis(150));
            }
        }
    }

    log(
        &host,
        "log.error",
        format!("http.serve on {port} failed: {last_error}"),
    );
    2
}

#[no_mangle]
pub extern "C" fn muzeeka_plugin_stop() {
    let host = HOST.lock().ok().and_then(|mut slot| slot.take());
    if let Some(host) = host {
        let _ = host.call("http.stop", "{}");
    }
}
